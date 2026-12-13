// Compare the production shadow shader against known blockers on a split atlas.
template <typename VertexShader, typename PixelShader>
static void verifyContactShadows(VertexShader vs, PixelShader ps) {
    using DirectX::PackedVector::XMConvertFloatToHalf;
    using DirectX::PackedVector::XMConvertHalfToFloat;
    constexpr UINT side = 32, columns = 2, rows = 4, samples = 64;
    vector<array<uint16_t, 4>> atlas(side * side * columns);
    for (UINT y = 0; y < side; ++y)
        for (UINT x = 0; x < side * columns; ++x)
            if (x < side / 2 || x >= side) {
                // The second tile is entirely opaque. The first tile must never sample it.
                atlas[y * (side * columns) + x] = {XMConvertFloatToHalf(.375f), 0, 0,
                                                         XMConvertFloatToHalf(1.f)};
            }
    auto depth = texture(DXGI_FORMAT_R16G16B16A16_FLOAT, D3D11_BIND_SHADER_RESOURCE, side * columns, side);
    auto upload = [&] {
        ctx->UpdateSubresource(depth.Get(), 0, nullptr, atlas.data(), side * columns * sizeof(atlas[0]), 0);
    };
    upload();
    ComPtr<ID3D11ShaderResourceView> source;
    check(device->CreateShaderResourceView(depth.Get(), nullptr, &source));

    shader += R"(
float4 contactTestVertex(uint vertex : SV_VertexID) : SV_Position {
    float2 clip = float2(vertex == 1u ? 3.0 : -1.0, vertex == 2u ? -3.0 : 1.0);
    return float4(clip, 0.0, 1.0);
}
float4 contactTestPixel(float4 position : SV_Position) : SV_Target {
    uint row = (uint)position.y;
    bool spot = row >= 2;
    float depth = (row & 1u) ? 24.0 : (spot ? 12.04 / (1.0 - 0.75 / 16.0) : 12.79);
    float worldTexel = spot ? depth / 16.0 : 1.0;
    float z = spot ? depth : depth - 16.0;
    float x = (position.x - 32.0) * (1.0 / 8.0) * worldTexel;
    float4 origin = float4(0, 0, 0, 32);
    float4 direction = float4(0, 0, 1, spot ? 6.0 : 4.0);
    float edge = solidShadow(float3(x, 0, z), 0.0, 1.0, origin, direction, 0.707106781, 4.0);
    float border = solidShadow(float3(15.8 * worldTexel, 0, z), 0.0, 1.0, origin, direction, 0.707106781, 4.0);
    return float4(edge, border, 0, 1);
}
)";
    auto vertex = vs("contactTestVertex");
    auto pixel = ps("contactTestPixel");
    auto result = texture(DXGI_FORMAT_R16G16B16A16_FLOAT, D3D11_BIND_RENDER_TARGET, samples, rows);
    ComPtr<ID3D11RenderTargetView> target;
    check(device->CreateRenderTargetView(result.Get(), nullptr, &target));
    Vec registers[258] = {};
    D3D11_BUFFER_DESC cb = {sizeof(registers), D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER};
    ComPtr<ID3D11Buffer> params;
    check(device->CreateBuffer(&cb, nullptr, &params));
    ctx->PSSetConstantBuffers(0, 1, params.GetAddressOf());
    ctx->PSSetShaderResources(1, 1, source.GetAddressOf());
    D3D11_VIEWPORT viewport = {0, 0, samples, rows, 0, 1};
    ctx->RSSetViewports(1, &viewport);
    ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ctx->VSSetShader(vertex.Get(), nullptr, 0);
    ctx->PSSetShader(pixel.Get(), nullptr, 0);

    auto draw = [&](bool contact) {
        float bits = float(side | (columns << 12) | (128u << 16));
        registers[156].w = contact ? -bits : bits;
        ctx->UpdateSubresource(params.Get(), 0, nullptr, registers, 0, 0);
        ctx->OMSetRenderTargets(1, target.GetAddressOf(), nullptr);
        ctx->Draw(3, 0);
        ctx->OMSetRenderTargets(0, nullptr, nullptr);
        return readLightPixels(result.Get(), samples, rows);
    };
    array<array<UINT, rows>, 2> widths{};
    for (int contact = 0; contact < 2; ++contact) {
        auto pixels = draw(contact != 0);
        for (UINT row = 0; row < rows; ++row) {
            float previous = 0.0f;
            for (UINT x = 0; x < samples; ++x) {
                uint64_t pixel = pixels[row * samples + x];
                float lit = XMConvertHalfToFloat(uint16_t(pixel));
                float border = XMConvertHalfToFloat(uint16_t(pixel >> 16));
                if (!(lit >= previous - .001f && lit <= 1.f && border == 1.f))
                    throw runtime_error("Shadow transition or atlas tile boundary is unstable");
                if ((x == 0 && lit != 0.f) || (x == samples - 1 && lit != 1.f))
                    throw runtime_error("Expected a complete shadow-to-light transition");
                widths[contact][row] += lit > .1f && lit < .9f;
                previous = lit;
            }
        }
    }
    printf("light,fixed_near,fixed_far,contact_near,contact_far\n");
    for (UINT row = 0; row < rows; row += 2) {
        printf("%s,%u,%u,%u,%u\n", row == 0 ? "directional" : "spot",
               widths[0][row], widths[0][row + 1], widths[1][row], widths[1][row + 1]);
        if (widths[0][row] != widths[0][row + 1] ||
            widths[1][row] < 2 || widths[1][row] * 2 >= widths[1][row + 1] ||
            widths[1][row + 1] < 24)
            throw runtime_error("Expected sharper contacts and separated soft penumbrae");
    }

    // At distant receivers the filter has a five-texel footprint. A single
    // semitransparent texel column stays visible as it crosses that footprint.
    for (UINT y = 0; y < side; ++y)
        for (UINT x = 0; x < side; ++x)
            atlas[y * (side * columns) + x] = {XMConvertFloatToHalf(.375f), 0, 0,
                                                 XMConvertFloatToHalf(x == side / 2 ? .75f : 0.f)};
    upload();
    auto thin = draw(true);
    printf("light,thin_shadow_phase_samples,max_error\n");
    for (UINT row = 1; row < rows; row += 2) {
        float error = 0.f;
        size_t inShadow = 0;
        for (UINT x = 0; x < samples; ++x) {
            double center = 15.5 + (x + .5 - 32.) / 8.;
            double overlap = max(0., min(16.5, center + 2.5) - max(15.5, center - 2.5));
            double expected = 1. - .75 * overlap / 5.;
            float actual = XMConvertHalfToFloat(uint16_t(thin[row * samples + x]));
            if (!isfinite(actual))
                throw runtime_error("Nonfinite thin-caster transmission");
            error = max(error, float(abs(actual - expected)));
            inShadow += overlap > 0;
        }
        printf("%s,%zu,%.7f\n", row == 1 ? "directional" : "spot", inShadow, error);
        if (inShadow != 48 || error > .001f)
            throw runtime_error("Thin caster does not match the analytic pixel coverage");
    }
}
