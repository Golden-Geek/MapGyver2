// Compare the dedicated and general programs over the exact same five pools.
// Use the product's premultiplied blend factors. No simulation or CPU readback
// runs inside a timed interval.
template <typename Vertex, typename Pixel>
static void compareSprites(int rounds, Vec (&regs)[258], ID3D11Buffer *params, ID3D11RenderTargetView *target,
                           ID3D11Texture2D *color, Vertex vs, Pixel ps) {
    auto general = vs("vertex"), dedicated = vs("spriteVertex");
    auto generalPixel = ps("pixel"), dedicatedPixel = ps("spritePixel");
    mt19937 gen(37);
    uniform_real_distribution<float> sample(-1, 1);
    vector<Particle> data(slots);
    ComPtr<ID3D11ShaderResourceView> pools[5];
    for (auto &pool : pools) {
        for (UINT i = 9; i < slots; ++i) {
            data[i] = {{4.25f * sample(gen), 2.3f * sample(gen), 5.f + 0.75f * sample(gen), 1.f + sample(gen)},
                       {sample(gen), sample(gen), sample(gen), 2.f},
                       {0.08f, 0.7f + 0.2f * sample(gen), 1.f, 0.4f}, {}};
        }
        D3D11_BUFFER_DESC b = {slots * 64, D3D11_USAGE_IMMUTABLE, D3D11_BIND_SHADER_RESOURCE, 0,
                               D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, 64};
        D3D11_SUBRESOURCE_DATA init = {data.data()};
        ComPtr<ID3D11Buffer> buffer;
        check(device->CreateBuffer(&b, &init, &buffer));
        check(device->CreateShaderResourceView(buffer.Get(), nullptr, &pool));
    }
    ComPtr<ID3D11BlendState> blends[3];
    for (int i = 0; i < 3; ++i) {
        D3D11_BLEND_DESC desc = {};
        auto &rt = desc.RenderTarget[0];
        rt.BlendEnable = TRUE;
        rt.SrcBlend = rt.SrcBlendAlpha = D3D11_BLEND_ONE;
        rt.DestBlend = i == 0 ? D3D11_BLEND_ONE : i == 1 ? D3D11_BLEND_INV_SRC_ALPHA : D3D11_BLEND_INV_SRC_COLOR;
        rt.DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
        rt.BlendOp = rt.BlendOpAlpha = D3D11_BLEND_OP_ADD;
        rt.RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL;
        check(device->CreateBlendState(&desc, &blends[i]));
    }
    regs[7] = {2, 0, 1, 0};
    regs[8].y = 5000000;
    regs[156] = {};
    auto draw = [&](bool sprite, int blend, bool full) {
        D3D11_VIEWPORT viewport = {0, 0, float(width), float(height), 0, 1};
        ctx->RSSetViewports(1, &viewport);
        ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        ctx->VSSetShader(sprite ? dedicated.Get() : general.Get(), nullptr, 0);
        ctx->PSSetShader(sprite ? dedicatedPixel.Get() : generalPixel.Get(), nullptr, 0);
        ctx->OMSetRenderTargets(1, &target, nullptr);
        ctx->OMSetBlendState(blends[blend].Get(), nullptr, UINT_MAX);
        float black[4] = {};
        ctx->ClearRenderTargetView(target, black);
        for (int i = 0; i < (full ? 5 : 1); ++i) {
            regs[161].w = float(i);
            ctx->UpdateSubresource(params, 0, nullptr, regs, 0, 0);
            ctx->VSSetShaderResources(0, 1, pools[i].GetAddressOf());
            ctx->DrawInstanced(regs[2].w == -5 ? 10 : 4, full ? slots : 10009, 0, 0);
        }
        ctx->OMSetRenderTargets(0, nullptr, nullptr);
    };
    Vec base[258];
    copy_n(regs, 258, base);
    auto compare = [&](const char *name, int blend = 1, bool full = false) {
        draw(false, blend, full);
        auto reference = readLightPixels(color);
        draw(true, blend, full);
        auto candidate = readLightPixels(color);
        UINT covered = 0, differences = 0;
        for (size_t i = 0; i < reference.size(); i++) {
            covered += (reference[i] >> 48) != 0;
            differences += candidate[i] != reference[i];
        }
        fprintf(stderr, "%s: %u covered, %u changed\n", name, covered, differences);
        if (!covered || differences)
            throw runtime_error("Sprite color or coverage mismatch");
        copy_n(base, 258, regs);
    };
    compare("additive", 0, true);
    compare("alpha", 1, true);
    regs[8].w = 32768;
    compare("screen", 2);
    regs[7].x = 7;
    regs[7].y = 0.8f;
    regs[8].w = 4096;
    regs[86].w = 0;
    compare("square");
    regs[3].w = 0;
    regs[81].w = 4;
    compare("velocity");
    regs[91].w = 2;
    regs[96].w = 6;
    compare("blur");
    regs[2].z = 10;
    regs[2].w = -5;
    regs[3] = {1, 0, 0, 0};
    regs[5] = {0, 0, -1, 0};
    regs[7].x = 12;
    compare("panorama");
    auto query = [](D3D11_QUERY kind) {
        D3D11_QUERY_DESC desc = {kind, 0};
        ComPtr<ID3D11Query> q;
        check(device->CreateQuery(&desc, &q));
        return q;
    };
    auto window = query(D3D11_QUERY_TIMESTAMP_DISJOINT), start = query(D3D11_QUERY_TIMESTAMP),
         end = query(D3D11_QUERY_TIMESTAMP);
    printf("blend,program,round,camera_ms\n");
    for (int blend = 0; blend <= 1 && rounds > 0; ++blend) {
        for (int round = -6; round < rounds; ++round) {
            for (int order = 0; order < 2; ++order) {
                bool sprite = (round + order) % 2 != 0;
                ctx->Begin(window.Get());
                ctx->End(start.Get());
                draw(sprite, blend, true);
                ctx->End(end.Get());
                ctx->End(window.Get());
                ctx->Flush();
                D3D11_QUERY_DATA_TIMESTAMP_DISJOINT timing;
                get(window.Get(), timing);
                UINT64 begin, finish;
                get(start.Get(), begin);
                get(end.Get(), finish);
                if (timing.Disjoint || !timing.Frequency || finish < begin)
                    throw runtime_error("Invalid sprite timestamps");
                if (round >= 0)
                    printf("%s,%s,%d,%.6f\n", blend ? "alpha" : "additive", sprite ? "sprite" : "general",
                           round, (finish - begin) * 1000.0 / timing.Frequency);
            }
        }
    }
}
