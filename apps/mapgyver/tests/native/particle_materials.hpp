// Read the actual shader's coefficients and check them against double-precision
// integration of the GGX distribution and the Schlick/Smith BRDF.
static array<double, 2> studioBandReference(double roughness) {
    double q = pow(roughness, 4), total = 0, linear = 0, quadratic = 0;
    for (int i = 0; i < 8192; ++i) {
        double u = (i + .5) / (8192 * (1 + q));
        double reflectedCosine = 2 * (1 - u) / (1 + (q - 1) * u) - 1;
        total += reflectedCosine;
        linear += reflectedCosine * reflectedCosine;
        quadratic += reflectedCosine * (3 * reflectedCosine * reflectedCosine - 1) / 2;
    }
    return {linear / total, quadratic / total};
}

static array<double, 2> studioBrdfReference(double roughness, double view) {
    constexpr int polarSamples = 384, azimuthSamples = 384;
    array<double, azimuthSamples> cosines;
    for (int j = 0; j < azimuthSamples; ++j)
        cosines[j] = cos((j + .5) * 2 * pi / azimuthSamples);
    double q = pow(roughness, 4), white = 0, black = 0;
    double tangentView = sqrt(1 - view * view);
    double viewRoot = sqrt(q + (1 - q) * view * view);
    for (int i = 0; i < polarSamples; ++i) {
        double u = (i + .5) / polarSamples;
        double nh = sqrt((1 - u) / (1 + (q - 1) * u));
        double tangentHalf = sqrt(1 - nh * nh);
        for (auto cosine : cosines) {
            double vh = view * nh + tangentView * tangentHalf * cosine;
            double nl = 2 * vh * nh - view;
            if (nl <= 0)
                continue;
            // Evaluate projected BRDF divided by the half-vector sampling PDF.
            double lightRoot = sqrt(q + (1 - q) * nl * nl);
            double contribution = 2 * nl * vh / (nh * (nl * viewRoot + view * lightRoot));
            white += contribution;
            black += contribution * pow(1 - max(0., min(vh, 1.)), 5);
        }
    }
    return {white / (polarSamples * azimuthSamples), black / (polarSamples * azimuthSamples)};
}

template <typename VertexShader, typename PixelShader>
static void verifyStudioMaterials(VertexShader vs, PixelShader ps) {
    using DirectX::PackedVector::XMConvertHalfToFloat;
    constexpr UINT extent = 13;
    shader += R"(
float4 materialVertex(uint vertex : SV_VertexID) : SV_Position {
    float2 clip = float2(vertex == 1u ? 3.0 : -1.0, vertex == 2u ? -3.0 : 1.0);
    return float4(clip, 0.0, 1.0);
}
float4 materialPixel(float4 position : SV_Position) : SV_Target {
    float roughness = min(1.0, 0.04 + 0.08 * floor(position.x));
    float view = 0.025 + 0.975 * floor(position.y) / 12.0;
    return float4(studioReflectionBands(roughness), studioBrdf(roughness, view));
}
)";
    auto result = texture(DXGI_FORMAT_R16G16B16A16_FLOAT, D3D11_BIND_RENDER_TARGET, extent, extent);
    ComPtr<ID3D11RenderTargetView> target;
    check(device->CreateRenderTargetView(result.Get(), nullptr, &target));
    auto vertex = vs("materialVertex");
    auto pixel = ps("materialPixel");
    D3D11_VIEWPORT viewport = {0, 0, extent, extent, 0, 1};
    ctx->RSSetViewports(1, &viewport);
    ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ctx->VSSetShader(vertex.Get(), nullptr, 0);
    ctx->PSSetShader(pixel.Get(), nullptr, 0);
    ctx->OMSetRenderTargets(1, target.GetAddressOf(), nullptr);
    ctx->Draw(3, 0);
    ctx->OMSetRenderTargets(0, nullptr, nullptr);
    auto pixels = readLightPixels(result.Get(), extent, extent);
    array<double, 4> maxError{}, totalError{};
    for (UINT x = 0; x < extent; ++x) {
        double roughness = min(1., .04 + .08 * x);
        auto bands = studioBandReference(roughness);
        for (UINT y = 0; y < extent; ++y) {
            auto brdf = studioBrdfReference(roughness, .025 + .975 * y / 12);
            array<double, 4> expected = {bands[0], bands[1], brdf[0], brdf[1]};
            uint64_t raw = pixels[y * extent + x];
            for (int channel = 0; channel < 4; ++channel) {
                double value = XMConvertHalfToFloat(uint16_t(raw >> (16 * channel)));
                if (!(value >= 0. && value <= 1.))
                    throw runtime_error("Studio response outside its normalized range");
                double error = abs(value - expected[channel]);
                maxError[channel] = max(maxError[channel], error);
                totalError[channel] += error;
            }
        }
    }
    printf("component,max_absolute_error,mean_absolute_error\n");
    constexpr array<const char*, 4> components = {"linear_band", "quadratic_band", "white_brdf", "black_brdf"};
    constexpr array<double, 4> tolerance = {.001, .002, .09, .065};
    for (size_t channel = 0; channel < components.size(); ++channel) {
        printf("%s,%.8f,%.8f\n", components[channel], maxError[channel], totalError[channel] / pixels.size());
        if (maxError[channel] > tolerance[channel])
            throw runtime_error("Studio filter exceeds the numerical integration error limit");
    }
}
