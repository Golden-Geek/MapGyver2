// The Rust test exports the same packed light parameters as the live app.
// Compare raw FP16 targets before collecting any timings, one fixture at a time.
static vector<uint64_t> readLightPixels(ID3D11Texture2D *source, UINT columns = width, UINT rows = height) {
    D3D11_TEXTURE2D_DESC desc;
    source->GetDesc(&desc);
    if (desc.Format != DXGI_FORMAT_R16G16B16A16_FLOAT || desc.Width != columns || desc.Height != rows)
        throw runtime_error("Unexpected lighting target");
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ComPtr<ID3D11Texture2D> staging;
    check(device->CreateTexture2D(&desc, nullptr, &staging));
    ctx->CopyResource(staging.Get(), source);
    D3D11_MAPPED_SUBRESOURCE map;
    check(ctx->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &map));
    vector<uint64_t> pixels(columns * rows);
    for (UINT y = 0; y < rows; ++y)
        memcpy(&pixels[y * columns], (char *)map.pData + y * map.RowPitch, columns * sizeof(uint64_t));
    ctx->Unmap(staging.Get(), 0);
    return pixels;
}

static void checkLightingError(const char *name, const vector<uint64_t>& direct, const vector<uint64_t>& deferred) {
    using DirectX::PackedVector::XMConvertHalfToFloat;
    double sum = 0, peak = 0;
    size_t different = 0, above = 0, covered = 0;
    for (size_t i = 0; i < direct.size(); ++i) {
        for (int c = 0; c < 4; ++c)
            if (((direct[i] >> (16*c)) & 0x7c00) == 0x7c00 ||
                ((deferred[i] >> (16*c)) & 0x7c00) == 0x7c00)
                throw runtime_error("Nonfinite lighting color");
        if ((direct[i] >> 48) != (deferred[i] >> 48))
            throw runtime_error("Deferred coverage mismatch");
        covered += (direct[i] >> 48) != 0;
        if (direct[i] == deferred[i])
            continue;
        different++;
        double error = 0;
        for (int c = 0; c < 3; ++c) {
            double a = XMConvertHalfToFloat(uint16_t(direct[i] >> (16*c)));
            double b = XMConvertHalfToFloat(uint16_t(deferred[i] >> (16*c)));
            error = max(error, abs(a-b)/max(1.0, a));
        }
        peak = max(peak, error);
        sum += error;
        above += error > 0.005;
    }
    fprintf(stderr, "%s: %zu covered, %zu changed, %zu above 0.005, mean %.9g, peak %.9g\n", name, covered,
            different, above, sum/direct.size(), peak);
    if (!covered || sum/direct.size() > 0.0002 || above > direct.size()/10000)
        throw runtime_error("Deferred image error");
}

template <typename Draw>
static void compareLightGrids(const char *file, int rounds, Vec (&regs)[258], ID3D11Texture2D *color, Draw draw,
                              bool deferred) {
    static_assert(sizeof(Vec) == 16);
    ifstream input(file, ios::binary);
    auto query = [](D3D11_QUERY kind) {
        D3D11_QUERY_DESC desc = {kind, 0};
        ComPtr<ID3D11Query> q;
        check(device->CreateQuery(&desc, &q));
        return q;
    };
    auto window = query(D3D11_QUERY_TIMESTAMP_DISJOINT), start = query(D3D11_QUERY_TIMESTAMP),
         end = query(D3D11_QUERY_TIMESTAMP);
    printf("rig,round,%s\n", deferred ? "forward_ms,deferred_ms" : "direct_ms,clustered_ms");
    for (const char *name : {"local", "spots", "overlap"}) {
        Vec block[256];
        if (!input.read(reinterpret_cast<char *>(block), sizeof(block)) || block[156].w != -32)
            throw runtime_error("Light register fixture missing or invalid");
        for (int i = 57; i < 81; ++i)
            regs[i] = block[i - 2];
        for (int i = 138; i < 140; ++i)
            regs[i] = block[i - 2];
        for (int i = 162; i < 258; ++i)
            regs[i] = block[i - 2];
        regs[2] = {0, 0, 0, .534f};
        regs[3] = {1, 0, 0, 2.67f};
        regs[4] = {0, 0, -1, 0};
        regs[5] = {0, 0, 1, 0};
        regs[7].x = 2;
        regs[158].z = 0;
        regs[158].w = 32;
        draw(false);
        auto direct = readLightPixels(color);
        regs[158].w = -32;
        draw(false);
        auto clustered = readLightPixels(color);
        size_t mismatch = 0, lit = 0;
        for (size_t i = 0; i < direct.size(); ++i) {
            for (int component = 0; component < 4; ++component)
                if (((direct[i] >> (16 * component)) & 0x7c00) == 0x7c00)
                    throw runtime_error("Nonfinite lighting reference");
            mismatch += direct[i] != clustered[i];
            lit += (direct[i] & 0xffffffffffffull) != 0;
        }
        fprintf(stderr, "%s: %zu lit, %zu mismatches in %zu pixels\n", name, lit, mismatch, direct.size());
        if (mismatch || lit < 100000)
            throw runtime_error("Clustered lighting differs from direct evaluation or is empty");
        if (deferred) {
            draw(true);
            checkLightingError(name, clustered, readLightPixels(color));
        }
        for (int round = -6; round < rounds; ++round) {
            double ms[2];
            for (int j = 0; j < 2; ++j) {
                bool grid = (round + j) % 2 != 0;
                regs[158].w = (grid || deferred) ? -32.f : 32.f;
                ctx->Begin(window.Get());
                ctx->End(start.Get());
                draw(grid && deferred);
                ctx->End(end.Get());
                ctx->End(window.Get());
                ctx->Flush();
                D3D11_QUERY_DATA_TIMESTAMP_DISJOINT timing;
                get(window.Get(), timing);
                UINT64 a, b;
                get(start.Get(), a);
                get(end.Get(), b);
                if (timing.Disjoint || b <= a)
                    throw runtime_error("Invalid lighting timestamp");
                ms[grid] = (b - a) * (1000. / timing.Frequency);
            }
            if (round >= 0)
                printf("%s,%d,%.6f,%.6f\n", name, round, ms[0], ms[1]);
        }
    }
    if (input.peek() != EOF)
        throw runtime_error("Unexpected light fixture size");
}
