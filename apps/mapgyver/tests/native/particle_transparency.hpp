// Included by particle_sphere.cpp after the shared shader and device helpers.
#include <DirectXPackedVector.h>

struct TransparentLayers {
    ComPtr<ID3D11RenderTargetView> sums[2];
    ComPtr<ID3D11ShaderResourceView> samples[2];
    ComPtr<ID3D11BlendState> add, over;
    ComPtr<ID3D11DepthStencilState> test;
    ComPtr<ID3D11VertexShader> vertex;
    ComPtr<ID3D11PixelShader> pixel;

    TransparentLayers() {
        for (int i = 0; i < 2; ++i) {
            auto t = texture(i ? DXGI_FORMAT_R16_FLOAT : DXGI_FORMAT_R16G16B16A16_FLOAT,
                             D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE);
            check(device->CreateRenderTargetView(t.Get(), nullptr, &sums[i]));
            check(device->CreateShaderResourceView(t.Get(), nullptr, &samples[i]));
        }
        D3D11_BLEND_DESC blend = {};
        blend.RenderTarget[0] = {TRUE,
                                 D3D11_BLEND_ONE,
                                 D3D11_BLEND_ONE,
                                 D3D11_BLEND_OP_ADD,
                                 D3D11_BLEND_ONE,
                                 D3D11_BLEND_ONE,
                                 D3D11_BLEND_OP_ADD,
                                 D3D11_COLOR_WRITE_ENABLE_ALL};
        check(device->CreateBlendState(&blend, &add));
        blend.RenderTarget[0].DestBlend = blend.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
        check(device->CreateBlendState(&blend, &over));
        D3D11_DEPTH_STENCIL_DESC depth = {TRUE, D3D11_DEPTH_WRITE_MASK_ZERO, D3D11_COMPARISON_LESS};
        check(device->CreateDepthStencilState(&depth, &test));
        // The text overlay uses a generated table. The resolve does not access it.
        ifstream file("golden/crates/golden_video/src/native/shader.hlsl");
        if (!file)
            throw runtime_error("Missing Golden shader");
        shader = "static const uint2 canvas_font[128] = (uint2[128])0;\n" +
                 string(istreambuf_iterator<char>(file), {});
        auto vs = compile("vs_main", "vs_5_0"), ps = compile("ps_weighted", "ps_5_0");
        check(device->CreateVertexShader(vs->GetBufferPointer(), vs->GetBufferSize(), nullptr, &vertex));
        check(device->CreatePixelShader(ps->GetBufferPointer(), ps->GetBufferSize(), nullptr, &pixel));
    }

    void begin(ID3D11DepthStencilView *depth) {
        float zero[4] = {};
        ID3D11RenderTargetView *targets[] = {sums[0].Get(), sums[1].Get()};
        for (auto target : targets)
            ctx->ClearRenderTargetView(target, zero);
        ctx->OMSetDepthStencilState(test.Get(), 0);
        ctx->OMSetRenderTargets(2, targets, depth);
        ctx->OMSetBlendState(add.Get(), nullptr, UINT_MAX);
    }

    void resolve(ID3D11RenderTargetView *target) {
        ctx->OMSetRenderTargets(1, &target, nullptr);
        ctx->OMSetDepthStencilState(nullptr, 0);
        ctx->OMSetBlendState(over.Get(), nullptr, UINT_MAX);
        ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx->VSSetShader(vertex.Get(), nullptr, 0);
        ctx->PSSetShader(pixel.Get(), nullptr, 0);
        ID3D11ShaderResourceView *src[] = {samples[0].Get(), samples[1].Get()};
        ctx->PSSetShaderResources(0, 2, src);
        ctx->Draw(3, 0);
        src[0] = src[1] = nullptr;
        ctx->PSSetShaderResources(0, 2, src);
        ctx->OMSetBlendState(nullptr, nullptr, UINT_MAX);
    }
};

// Test each raw pixel before resizing, transfer functions or 8-bit encoding.
// Verify that a constant opacity never creates holes or extra coverage.
void verifyLayer(ID3D11Texture2D *texture, Vec *regs, int mode, float alpha, float boost) {
    D3D11_TEXTURE2D_DESC desc;
    texture->GetDesc(&desc);
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ComPtr<ID3D11Texture2D> staging;
    check(device->CreateTexture2D(&desc, nullptr, &staging));
    ctx->CopyResource(staging.Get(), texture);
    D3D11_MAPPED_SUBRESOURCE map;
    check(ctx->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &map));
    UINT mismatches = 0, hits = 0;
    double error = 0, rgbError = 0;
    for (UINT y = 0; y < desc.Height; ++y)
        for (UINT x = 0; x < desc.Width; ++x) {
            auto pixel =
                reinterpret_cast<UINT16 *>(static_cast<char *>(map.pData) + y * map.RowPitch) + 4 * x;
            auto read = [&](int i) {
                auto value = DirectX::PackedVector::XMConvertHalfToFloat(pixel[i]);
                if (!isfinite(value))
                    throw runtime_error("Non-finite half float");
                return value;
            };
            bool inside = reference(regs, mode, x, y) < 1;
            double expected = inside ? alpha : 0;
            double opacity = read(3);
            if (inside)
                ++hits;
            if ((opacity > 0) != (expected > 0))
                ++mismatches;
            error = max(error, abs(opacity - expected));
            if (mode == 0) {
                double tint[] = {0.8, 0.5, 0.2};
                for (int i = 0; i < 3; ++i) {
                    double desired = expected * tint[i] * boost;
                    rgbError = max(rgbError, abs(read(i) - desired) / max(1.0, desired));
                }
            }
        }
    ctx->Unmap(staging.Get(), 0);
    fprintf(stderr,
            "%s opacity %.7g boost %g: %u interior, %u mismatches, alpha error %.9g, RGB error %.9g\n",
            mode == 0 ? "camera" : "shadow", alpha, boost, hits, mismatches, error, rgbError);
    if (!hits || mismatches || error > 0.001 || rgbError > 0.003)
        throw runtime_error("Solid opacity mismatch");
}
