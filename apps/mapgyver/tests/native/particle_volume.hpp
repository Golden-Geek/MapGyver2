// Isolate the same two fullscreen passes as the camera. The default 8 px
// tiles and 64 slices fill a 1920 x 1080 atlas for a 1080p camera.
struct VolumeLayers {
    ComPtr<ID3D11RenderTargetView> targets[3];
    ComPtr<ID3D11ShaderResourceView> samples[3];

    void prepare(Vec (&regs)[258], bool cloud) {
        for (int i = 0; i < (cloud ? 3 : 2); ++i) {
            auto t = texture(DXGI_FORMAT_R16G16B16A16_FLOAT,
                             D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE);
            check(device->CreateRenderTargetView(t.Get(), nullptr, &targets[i]));
            check(device->CreateShaderResourceView(t.Get(), nullptr, &samples[i]));
        }
        regs[140] = {0.108f, 1 / 1.08f, 0.25f, 12};
        regs[141] = {1, 1, 1, 0};
        regs[142] = {0, 0, 64, 0};
        regs[143] = {};
        regs[144] = {width, height, width / 8, height / 8};
        const float settings = float((256 << 13) | 256);
        regs[146] = {settings, settings, settings, 0};
    }

    void deposit(Vec (&regs)[258], ID3D11Buffer *params, UINT count, ID3D11BlendState *blend) {
        regs[0] = {width, height, 0, 0};
        regs[1].w = 2;
        regs[156].x = 5;
        ctx->UpdateSubresource(params, 0, nullptr, regs, 0, 0);
        D3D11_VIEWPORT viewport = {0, 0, width, height, 0, 1};
        ctx->RSSetViewports(1, &viewport);
        ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        float black[4] = {};
        ctx->ClearRenderTargetView(targets[2].Get(), black);
        ctx->OMSetRenderTargets(1, targets[2].GetAddressOf(), nullptr);
        ctx->OMSetBlendState(blend, nullptr, UINT_MAX);
        ctx->DrawInstanced(regs[2].w == -5 ? 10 : 4, count, 0, 0);
        ctx->OMSetRenderTargets(0, nullptr, nullptr);
        ctx->OMSetBlendState(nullptr, nullptr, UINT_MAX);
        ctx->PSSetShaderResources(5, 1, samples[2].GetAddressOf());
    }

    void render(Vec (&regs)[258], ID3D11Buffer *params, ID3D11DepthStencilView *depth,
                ID3D11ShaderResourceView *shadow, ID3D11Query *afterScatter = nullptr) {
        regs[156].x = 5;
        regs[1].w = -3;
        regs[0] = {width, height, 0, 0};
        D3D11_VIEWPORT viewport = {0, 0, width, height, 0, 1};
        ctx->RSSetViewports(1, &viewport);
        ID3D11ShaderResourceView *empty = nullptr;
        float black[4] = {};
        for (int i = 0; i < 2; ++i) {
            regs[142].w = float(i);
            ctx->UpdateSubresource(params, 0, nullptr, regs, 0, 0);
            ctx->OMSetRenderTargets(1, targets[i].GetAddressOf(), depth);
            ctx->ClearDepthStencilView(depth, D3D11_CLEAR_DEPTH, 1, 0);
            ctx->ClearRenderTargetView(targets[i].Get(), black);
            ctx->PSSetShaderResources(1, 1, i ? &empty : &shadow);
            ctx->PSSetShaderResources(4, 1, i ? samples[0].GetAddressOf() : &empty);
            ctx->DrawInstanced(3, 1, 0, 0);
            ctx->OMSetRenderTargets(0, nullptr, nullptr);
            if (i == 0 && afterScatter)
                ctx->End(afterScatter);
        }
        ctx->PSSetShaderResources(4, 1, samples[1].GetAddressOf());
        regs[142].w = 0;
    }

    void finish(Vec (&regs)[258]) {
        ID3D11ShaderResourceView *empty[2] = {};
        ctx->PSSetShaderResources(4, 2, empty);
        regs[145] = {};
        regs[156].x = 1;
    }
};

// Project one known subcell particle through the end of an atlas row. The
// integral of its optical depth should stay constant as the camera moves.
void verifyCloud(Vec (&regs)[258], VolumeLayers &haze, ID3D11Buffer *params,
                 ID3D11DepthStencilView *depth, ID3D11BlendState *blend) {
    using DirectX::PackedVector::XMConvertHalfToFloat;
    Vec saved[258];
    copy_n(regs, 258, saved);
    regs[7].x = 2;
    regs[140] = {0, 1, 0, 12};
    regs[156].w = 0;
    ComPtr<ID3D11Resource> resource;
    ComPtr<ID3D11Texture2D> scatter;
    haze.targets[0]->GetResource(&resource);
    check(resource.As(&scatter));
    constexpr int cols = width / 8, rows = height / 8;
    constexpr double radius = 2 * 2.67 / 450;
    constexpr double projected = radius * rows / 5.34;
    constexpr double pathStrength = 2 * radius * 32;
    constexpr std::pair<double, double> cases[] = {
        {0.4, 12}, {7.5, 12}, {7.75, 12}, {8.0, 12}, {8.25, 12}, {8.5, 12}, {63.6, 12},
        {0.4, 84}, {7.75, 84}, {8.25, 84}, {63.6, 84},
    };
    for (const auto &[z, range] : cases) {
        const bool automatic = range > 12;
        const double x = 120 + (z - floor(z)) - 0.5;
        const double logSpan = automatic ? log2(1 + range / 4) : 0;
        const double distance = automatic ? 4 * (exp2(z * logSpan / 64) - 1) : z * range / 64;
        regs[140].w = float(range);
        regs[2] = {float((120 - x) * 5.34 / rows), float(.25 * 5.34 / rows), float(5 - distance), .534f};
        regs[145] = {32, 1, 0, float(logSpan)};
        haze.deposit(regs, params, 10, blend);
        haze.render(regs, params, depth, nullptr);
        haze.finish(regs);
        auto pixels = readLightPixels(scatter.Get());
        double sum = 0, expectedSum = 0, error = 0;
        size_t active = 0;
        for (int v = 0; v < height; ++v)
            for (int u = 0; u < width; ++u) {
                const int layer = u / cols + 8 * (v / rows);
                const double dx = abs((u % cols + .5) - x);
                const double dy = abs((v % rows + .5) - 67.75);
                const double dz = abs(layer - clamp(z - .5, 0., 63.));
                const bool outside = dx >= 1 || dy >= 1 || dz >= 1;
                const double overlap = outside ? 0 : projected * projected * (1-dx) * (1-dy) * (1-dz);
                const double expected = pathStrength * overlap / (1 + .25 * overlap);
                expectedSum += expected;
                auto pixel = pixels[v * width + u];
                if (!pixel) continue;
                const double opacity = XMConvertHalfToFloat(uint16_t(pixel >> 48));
                if (!(opacity > 0 && opacity < 1))
                    throw runtime_error("Unexpected cloud opacity");
                if (outside)
                    throw runtime_error("Cloud leaked across a grid boundary");
                const double actual = -log1p(-opacity);
                sum += actual;
                error = max(error, abs(actual - expected));
                active++;
            }
        fprintf(stderr, "cloud %s z=%.2f: %zu cells, depth %.9g, max error %.9g\n",
                automatic ? "logarithmic" : "linear", z, active, sum, error);
        if (error > .00006 || abs(sum - expectedSum) > .0001)
            throw runtime_error("Cloud lost optical depth");
    }
    copy_n(saved, 258, regs);
}

// Verify the actual million-sphere timing scene before warmup. A shader
// that bypasses the volume for dense scenes would otherwise look fast.
void verifyConcert(const vector<uint64_t> &clear, const vector<uint64_t> &haze, bool cloud) {
    size_t solids = 0, changed = 0, sky = 0, fringe = 0, outside = 0;
    for (size_t i = 0; i < clear.size(); ++i) {
        for (int c = 0; c < 4; ++c)
            if (((clear[i] >> (16*c)) & 0x7c00) == 0x7c00 ||
                ((haze[i] >> (16*c)) & 0x7c00) == 0x7c00)
                throw runtime_error("Nonfinite concert color");
        if (cloud ? (clear[i] >> 48) == 0x3c00 : (clear[i] >> 48) != 0) {
            solids++;
            if ((clear[i] >> 48) != (haze[i] >> 48))
                throw runtime_error("Haze changed opaque coverage");
            changed += clear[i] != haze[i];
        } else if ((haze[i] >> 48) && (haze[i] & 0xffffffffffffull)) {
            sky++;
            if (cloud) {
                // Centers lie inside a 9 by 5 world-unit rectangle. The
                // density tent and camera lookup each reach one 8 px cell.
                double dx = abs(double(i % width) + .5 - width / 2) - 4.5 * height / 5.34;
                double dy = abs(double(i / width) + .5 - height / 2) - 2.5 * height / 5.34;
                if (max(dx, dy) > 16.01) {
                    if (clear[i] != haze[i])
                        throw runtime_error("Cloud extended beyond the filtered support");
                    outside++;
                } else if (clear[i] != haze[i]) {
                    fringe++;
                }
            }
        }
    }
    fprintf(stderr, "concert: %zu opaque, %zu changed, %zu lit background\n", solids, changed, sky);
    if (solids < 1000000 || changed < 1000000 || sky < 100000)
        throw runtime_error("Incomplete camera or volume in timing scene");
    if (cloud) {
        fprintf(stderr, "cloud background: %zu changed, %zu outside support\n", fringe, outside);
        if (!fringe || !outside || solids + sky != clear.size())
            throw runtime_error("Missing or incomplete cloud footprint");
    }
}

// Read the full linear camera image. Homogeneous haze under a directional
// light has an exact solution, including the transmittance of the background.
template <typename Draw>
void verifyHaze(Vec (&regs)[258], ID3D11Texture2D *color, Draw draw) {
    using DirectX::PackedVector::XMConvertHalfToFloat;
    Vec saved[258];
    copy_n(regs, 258, saved);
    regs[158] = {0, 0, 0, 1};
    regs[163] = {0, 0, 1, 0};
    regs[164] = {2, 1, .5f, 0};
    regs[156].w = 0;
    vector<uint64_t> lit;
    for (const char *name : {"uniform", "blackout", "recovery", "absorption", "anisotropic", "distance fade", "long range"}) {
        const bool blackout = string(name) == "blackout";
        const bool absorb = string(name) == "absorption";
        const float fade = string(name) == "distance fade" ? 4.f : 0.f;
        const float range = string(name) == "long range" ? 84.f : 12.f;
        const float density = range > 12.f ? .01f : .1f;
        const float g = string(name) == "anisotropic" ? 0.6f : 0;
        regs[140] = {density, absorb ? 0.f : 1.f, g, range};
        regs[143] = absorb ? Vec{.8f, .4f, .2f, 1} : Vec{};
        regs[145] = {0, 0, fade, range > 12.f ? log2f(1 + range / 4) : 0.f};
        regs[164] = blackout ? Vec{} : Vec{2, 1, .5f, 0};
        draw(9, false);
        auto pixels = readLightPixels(color);
        if (string(name) == "uniform")
            lit = pixels;
        if (string(name) == "recovery" && lit != pixels)
            throw runtime_error("Volume history left a trace");
        // The symmetric fade removes half the optical thickness of its span.
        double transmission = exp(-density * (range - .5 * fade));
        double phase = (1 - g*g) / (4 * pi * pow(1 + g*g + 2*g, 1.5));
        double red = absorb ? .8 * transmission : (blackout ? 0 : 2 * phase * (1 - transmission));
        double expected[] = {red, red/2, red/4, absorb ? 1 : 1 - transmission};
        double error = 0;
        for (auto pixel : pixels)
            for (int c = 0; c < 4; ++c) {
                double value = XMConvertHalfToFloat(uint16_t(pixel >> (16*c)));
                if (!isfinite(value) || (blackout && c < 3 && value != 0))
                    throw runtime_error("Invalid volume pixel or stale scattering");
                error = max(error, abs(value - expected[c]));
            }
        fprintf(stderr, "haze %s: %zu pixels, max error %.9g\n", name, pixels.size(), error);
        if (error > .001)
            throw runtime_error("Volume differs from analytic reference");
    }
    // The camera is orthographic. Recover world distance independently from
    // the reference ray/sphere solution. An emissive orange sphere isolates
    // the attenuation at the surface from the haze on the empty background.
    regs[140] = {.1f, 0, 0, 12};
    regs[143] = {};
    regs[158] = {0, 1, 0, 0};
    for (double alpha : {1., .5}) {
        regs[159].w = float(alpha);
        draw(10, alpha < 1.);
        auto pixels = readLightPixels(color);
        size_t hits = 0;
        double error = 0;
        for (UINT y = 0; y < height; ++y)
            for (UINT x = 0; x < width; ++x) {
                double z = reference(regs, 0, x, y);
                double opacity = z < 1. ? alpha : 0.;
                hits += z < 1.;
                double t = opacity ? opacity * exp(-.1 * (1. / (1. - z) - .95)) : 0.;
                double expected[] = {.8 * t, .5 * t, .2 * t, 1 - (1 - opacity) * exp(-1.2)};
                for (int c = 0; c < 4; ++c) {
                    double value = XMConvertHalfToFloat(uint16_t(pixels[y * width + x] >> (16*c)));
                    if (!isfinite(value))
                        throw runtime_error("Nonfinite volume composition");
                    error = max(error, abs(value - expected[c]));
                }
            }
        fprintf(stderr, "haze %s: %zu pixels, max error %.9g, %zu covered\n",
                alpha == 1 ? "opaque" : "fading", pixels.size(), error, hits);
        if (error > .002 || hits < 1000)
            throw runtime_error("Haze did not stop at surface depth");
    }
    copy_n(saved, 258, regs);
}
