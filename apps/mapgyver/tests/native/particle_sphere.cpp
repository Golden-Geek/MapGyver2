// D3D11 reference checks and isolated raster timings using MapGyver's actual shader entries.
// Build and run from the repository root. See tests/native/README.md for the commands.
#include <cmath>
#include <limits>
#define NOMINMAX
#include <d3d11.h>
#include <dxgi.h>
#include <d3dcompiler.h>
#include <wrl/client.h>
#include <algorithm>
#include <array>
#include <cstdio>
#include <fstream>
#include <numeric>
#include <random>
#include <string>
#include <vector>
#include <stdexcept>
using namespace Microsoft::WRL;
using namespace std;

void check(HRESULT hr) {
    if (FAILED(hr)) {
        fprintf(stderr, "HRESULT %08lx\n", hr);
        throw runtime_error("D3D failure");
    }
}
string source(const char *name) {
    ifstream f(string("apps/mapgyver/src/media/particle/") + name);
    if (!f)
        throw runtime_error(name);
    return string(istreambuf_iterator<char>(f), {});
}
string shader;
ComPtr<ID3DBlob> compile(const char *entry, const char *profile) {
    ComPtr<ID3DBlob> result, log;
    auto hr = D3DCompile(shader.data(), shader.size(), "probe", nullptr, nullptr, entry, profile, 0, 0,
                         &result, &log);
    if (FAILED(hr) && log)
        fprintf(stderr, "%s\n", (char *)log->GetBufferPointer());
    check(hr);
    return result;
}
struct Vec {
    float x, y, z, w;
};
struct Particle {
    Vec position, velocity, tint;
    UINT other[4];
};
static_assert(sizeof(Particle) == 64);
constexpr UINT slots = 1000000 + 9, width = 1920, height = 1080;
ComPtr<ID3D11Device> device;
ComPtr<ID3D11DeviceContext> ctx;
template <typename T> void get(ID3D11Query *q, T &result) {
    HRESULT hr;
    while ((hr = ctx->GetData(q, &result, sizeof(T), 0)) == S_FALSE)
        Sleep(1);
    check(hr);
}
ComPtr<ID3D11Texture2D> texture(DXGI_FORMAT format, UINT flags, UINT w = width, UINT h = height) {
    D3D11_TEXTURE2D_DESC desc = {w, h, 1, 1, format, {1, 0}, D3D11_USAGE_DEFAULT, flags};
    ComPtr<ID3D11Texture2D> t;
    check(device->CreateTexture2D(&desc, nullptr, &t));
    return t;
}

struct Vector {
    double x, y, z;
    Vector operator+(Vector b) const { return {x + b.x, y + b.y, z + b.z}; }
    Vector operator*(double k) const { return {x * k, y * k, z * k}; }
    double dot(Vector b) const { return x * b.x + y * b.y + z * b.z; }
    Vector unit() const { return *this * (1.0 / sqrt(dot(*this))); }
};
constexpr double pi = 3.141592653589793;
#include "particle_box.hpp"

// Independent double-precision ray equation for a particle centered on (0,0,5).
// Check every pixel, including clear pixels and both sides of panorama seams.
double reference(Vec *regs, int mode, int x, int y, BoxSample *box = nullptr) {
    double u = 2.0 * (x + .5) / regs[0].x - 1, v = 1 - 2.0 * (y + .5) / regs[0].y;
    auto c = regs[2], g = regs[3];
    Vector origin = {c.x, c.y, c.z - 5.0}, ray = {0, 0, 1};
    double nearZ = 0.0001;
    if (mode == 0 || mode == 7 || mode == 8) {
        double aspect = regs[0].x / regs[0].y;
        nearZ = mode == 0 ? .05 : mode == 7 ? 0 : .005;
        Vector right = {g.x, 0, g.z}, up = {0, 1, 0}, forward = {-g.z, 0, g.x};
        if (mode == 7 || (mode == 0 && g.w > 0)) {
            origin = origin + right * (u * aspect * g.w) + up * (v * g.w);
            ray = forward;
        } else {
            double lens = mode == 0 ? c.w : g.w;
            ray = forward + right * (u * aspect * lens) + up * (v * lens);
        }
    } else if (mode == 1) {
        ray = {(u - g.z) / (g.x * regs[4].w), (v - g.w) / (g.y * regs[4].w), 1};
    } else if (mode == 2) {
        double a = g.z + g.w * u;
        ray = Vector{g.x * sin(a) - regs[106].w, g.y * (1 + v) * .5 - regs[111].w, g.x * cos(a) - regs[116].w}
                  .unit();
    } else {
        double radial = hypot(u, v);
        if (mode != 5 && radial > 1)
            return 1;
        double theta = mode == 5 ? (1 - v) * pi / 2 : radial * (mode == 4 ? 7 * pi / 12 : pi / 2);
        double azimuth = mode == 5 ? u * pi : atan2(u, -v);
        ray = Vector{sin(theta) * sin(azimuth), cos(theta) / g.x, sin(theta) * cos(azimuth)}.unit();
    }
    double r = regs[7].x * 2.67 / 450.0;
    double z;
    if (regs[156].x == 2) {
        z = boxReference(regs, origin, ray, nearZ, r, box);
    } else {
        double a = ray.dot(ray), b = origin.dot(ray), d = b * b - a * (origin.dot(origin) - r * r);
        if (d < 0)
            return 1;
        z = (-b - sqrt(d)) / a;
        if (z < nearZ)
            z = (-b + sqrt(d)) / a;
    }
    if (z < nearZ)
        return 1;
    if (mode == 0 && g.w > 0)
        return 1 - 1 / (z + .95);
    if (mode >= 7)
        return min(1., z / regs[4].w);
    if (mode >= 2 && mode <= 5)
        return 1 - 1 / (1 + z);
    return 1 - nearZ / z;
}

#include "particle_transparency.hpp"
#include "particle_lights.hpp"
#include "particle_contact_shadows.hpp"
#include "particle_materials.hpp"
#include "particle_omni_shadows.hpp"
#include "particle_sprites.hpp"
#include "particle_volume.hpp"

int main(int argc, char **argv) try {
    bool rounded = argc > 3 && string(argv[3]) == "bevel";
    bool boxes = rounded || (argc > 3 && string(argv[3]) == "cube");
    bool mixed = argc > 3 && string(argv[3]) == "mixed";
    bool cloud = argc > 3 && string(argv[3]) == "cloud";
    bool volume = cloud || (argc > 3 && string(argv[3]) == "volume");
    bool specialize = argc > 3 && string(argv[3]) == "specialization";
    bool sprites = argc > 3 && string(argv[3]) == "sprites";
    bool materials = argc > 3 && string(argv[3]) == "materials";
    bool specular = argc > 3 && string(argv[3]) == "specular";
    bool contactShadows = argc > 3 && string(argv[3]) == "contact-shadows";
    bool contactTiming = argc > 3 && string(argv[3]) == "contact-timing";
    bool omniMotion = argc > 3 && string(argv[3]) == "omni-motion";
    bool shadowOrder = argc > 3 && string(argv[3]) == "shadow-order";
    bool kernel = argc > 3 && string(argv[3]) == "shadow-filter";
    bool compareSpots = specialize || shadowOrder || kernel || contactTiming
                        || (argc > 3 && string(argv[3]) == "deferred-spots");
    UINT instances = slots;
    if (compareSpots && argc == 5) {
        auto population = stoul(argv[4]);
        if (population < 1 || population > slots - 9)
            throw runtime_error("Invalid deferred population");
        instances = UINT(population) + 9;
    }
    bool spots = volume || compareSpots || (argc > 3 && string(argv[3]) == "spots");
    bool deferred = argc == 5 && string(argv[3]) == "deferred";
    bool clusters = deferred || (argc == 5 && string(argv[3]) == "clusters");
    if (argc > 3 && !mixed && !spots && !clusters && !boxes && !sprites && !materials && !specular &&
        !contactShadows && !omniMotion)
        throw runtime_error("Unknown particle probe mode");
    int rounds = argc > 1 ? stoi(argv[1]) : 40;
    ComPtr<IDXGIFactory1> factory;
    check(CreateDXGIFactory1(IID_PPV_ARGS(&factory)));
    for (UINT i = 0;; i++) {
        ComPtr<IDXGIAdapter1> adapter;
        check(factory->EnumAdapters1(i, &adapter));
        DXGI_ADAPTER_DESC1 desc;
        check(adapter->GetDesc1(&desc));
        if (argc > 2 ? i != stoul(argv[2]) : (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) != 0)
            continue;
        fprintf(stderr, "%ls\n", desc.Description);
        check(D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr, 0, nullptr, 0,
                                D3D11_SDK_VERSION, &device, nullptr, &ctx));
        break;
    }
    shader = source("particles.hlsl") + "\n" + source("solid.hlsl") + "\n" + source("box.hlsl") + "\n" +
             source("sphere.hlsl") + "\n" + source("volume.hlsl");
    auto vs = [](const char *entry) {
        auto code = compile(entry, "vs_5_0");
        ComPtr<ID3D11VertexShader> obj;
        check(device->CreateVertexShader(code->GetBufferPointer(), code->GetBufferSize(), nullptr, &obj));
        return obj;
    };
    auto ps = [](const char *entry) {
        auto code = compile(entry, "ps_5_0");
        ComPtr<ID3D11PixelShader> obj;
        check(device->CreatePixelShader(code->GetBufferPointer(), code->GetBufferSize(), nullptr, &obj));
        return obj;
    };
    if (materials) {
        verifyStudioMaterials(vs, ps);
        return 0;
    }
    if (contactShadows) {
        verifyContactShadows(vs, ps);
        return 0;
    }
    auto mesh = vs("vertex"), strip = vs(boxes ? "cubeRaster" : "sphereRaster");
    auto meshPixel = ps("pixel"), stripPixel = ps(boxes ? "cubePixel" : "spherePixel");
    // Benchmark the alternative of selecting the shape from a uniform
    // in the shader. The product uses specialized native entry points.
    ComPtr<ID3D11VertexShader> shared;
    ComPtr<ID3D11PixelShader> sharedPixel;
    if (specular) {
        const string filter = "sphereSpecularVariance(unitOrZero(surface / radius))";
        auto start = shader.find(filter);
        if (start == string::npos)
            throw runtime_error("Missing sphere specular antialiasing");
        shader.replace(start, filter.size(), "0.0");
        shared = strip;
        sharedPixel = ps("spherePixel");
    }
    if (kernel) {
        const string branch = "if (softness == 1.0)";
        auto start = shader.find(branch);
        if (start == string::npos)
            throw runtime_error("Missing one-texel shadow filter");
        shader.replace(start, branch.size(), "if (false)");
        shared = strip;
        sharedPixel = ps("spherePixel");
    }
    if (shadowOrder) {
        // Compare both forms on the very same surface buffers, atlas and light poses.
        // The control only changes the final comparison in the working tree shader.
        auto start = shader.find("precise float separation = depth -");
        auto end = shader.find('}', start);
        if (start == string::npos || end == string::npos)
            throw runtime_error("Missing ordered shadow comparison");
        shader.replace(start, end - start, "return depth <= tap.r + tap.g / SHADOW_STEPS ? 1.0 : 1.0 - tap.a;");
        shared = strip;
        sharedPixel = ps("spherePixel");
    }
    if (specialize) {
        shader += R"(
Raster sharedRaster(uint id : SV_VertexID, uint slot : SV_InstanceID) {
    return projectParticle(id, slot, true, ((uint)meshShape.x & 3u) == 2u && meshShape.z < 1.0);
}
AnalyticPixel sharedPixel(Raster input) {
    return shadeAnalytic(input, ((uint)meshShape.x & 3u) == 2u && meshShape.z < 1.0);
}
)";
        shared = vs("sharedRaster");
        sharedPixel = ps("sharedPixel");
    }
    mt19937 gen(37);
    uniform_real_distribution<float> rand(-1, 1);
    vector<Particle> data(slots);
    for (UINT i = 9; i < slots; i++) {
        data[i] = {{4.5f * rand(gen), 2.5f * rand(gen), 5.f + 0.5f * rand(gen), 0.f},
                   {0, 0, 0, 1000},
                   {0.8f, 0.5f, 0.2f, 1.f},
                   {0, 1, 0, 0}};
    }
    data[9].position = {0, 0, 5, 0};
    if (mixed) {
        for (UINT i = 9; i < slots; ++i)
            data[i].position.w = float((i - 9) % 1000) + 0.5f;
    }
    D3D11_BUFFER_DESC b = {slots * 64,
                           D3D11_USAGE_IMMUTABLE,
                           D3D11_BIND_SHADER_RESOURCE,
                           0,
                           D3D11_RESOURCE_MISC_BUFFER_STRUCTURED,
                           64};
    D3D11_SUBRESOURCE_DATA init = {data.data()};
    ComPtr<ID3D11Buffer> buffer;
    ComPtr<ID3D11ShaderResourceView> particles;
    check(device->CreateBuffer(&b, &init, &buffer));
    check(device->CreateShaderResourceView(buffer.Get(), nullptr, &particles));
    ctx->VSSetShaderResources(0, 1, particles.GetAddressOf());
    auto color = texture(DXGI_FORMAT_R16G16B16A16_FLOAT, D3D11_BIND_RENDER_TARGET);
    auto depth = texture(DXGI_FORMAT_D32_FLOAT, D3D11_BIND_DEPTH_STENCIL);
    auto shadow = texture(DXGI_FORMAT_R16G16B16A16_FLOAT,
                          D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE, 512, 512);
    auto shadowDepth = texture(DXGI_FORMAT_D32_FLOAT, D3D11_BIND_DEPTH_STENCIL, 512, 512);
    ComPtr<ID3D11RenderTargetView> target, shadowTarget;
    ComPtr<ID3D11DepthStencilView> dsv, shadowDsv;
    ComPtr<ID3D11ShaderResourceView> shadowSrv;
    check(device->CreateRenderTargetView(color.Get(), nullptr, &target));
    check(device->CreateRenderTargetView(shadow.Get(), nullptr, &shadowTarget));
    check(device->CreateShaderResourceView(shadow.Get(), nullptr, &shadowSrv));
    check(device->CreateDepthStencilView(depth.Get(), nullptr, &dsv));
    check(device->CreateDepthStencilView(shadowDepth.Get(), nullptr, &shadowDsv));
    D3D11_RASTERIZER_DESC rs = {D3D11_FILL_SOLID, D3D11_CULL_NONE, FALSE, 0, 0, 0, TRUE};
    ComPtr<ID3D11RasterizerState> rasterizer;
    check(device->CreateRasterizerState(&rs, &rasterizer));
    ctx->RSSetState(rasterizer.Get());
    Vec regs[258] = {};
    D3D11_BUFFER_DESC cb = {sizeof(regs), D3D11_USAGE_DEFAULT, D3D11_BIND_CONSTANT_BUFFER};
    ComPtr<ID3D11Buffer> params;
    check(device->CreateBuffer(&cb, nullptr, &params));
    ctx->VSSetConstantBuffers(0, 1, params.GetAddressOf());
    ctx->PSSetConstantBuffers(0, 1, params.GetAddressOf());
    ctx->CSSetConstantBuffers(0, 1, params.GetAddressOf());
    regs[0] = {width, height, 1.f / 60.f, 0};
    regs[1] = {slots, 0, 0, 0};
    regs[2] = {0, 0, 0, 0.534f};
    regs[3] = {1, 0, 0, 2.67f};
    regs[4] = {0, 0, -1, 0};
    regs[5] = {0, 0, 1, 0};
    regs[86].w = 0.5f;
    regs[101].w = 1;
    regs[157] = {1, 1, 1, 0.32f};
    regs[158] = {0.18f, 0, 0.24f, 2};
    regs[159] = {1, 0, 0, 1};
    regs[160] = {0, 1, 0, 1};
    regs[161] = {0, 0, 1, 0};
    regs[162] = {0, 0, 5, 12};
    regs[163] = {0, 0, 1, 0};
    regs[164] = {2.4f, 2.2f, 1.9f, 0};
    regs[165] = {0, 0, 0, 12};
    regs[166] = {-0.6f, 0, -0.8f, 0};
    regs[167] = {0.42f, 0.69f, 1.2f, 0};
    regs[8] = {0, 1000000, 0, 0};
    regs[156] = {1, 2, 0, 0};
    if (sprites) {
        compareSprites(rounds, regs, params.Get(), target.Get(), color.Get(), vs, ps);
        return 0;
    }
    TransparentLayers layers;
    UINT tileSize = 512;
    UINT tileColumns = spots ? 2 : 1;
    ComPtr<ID3D11RenderTargetView> buffers[2];
    ComPtr<ID3D11ShaderResourceView> samples[2];
    UINT boxIndices = boxes ? bindBoxIndices(rounded) : 0;
    if (deferred || compareSpots || volume || boxes || specular || omniMotion) {
        for (int i = 0; i < 2; ++i) {
            auto t = texture(DXGI_FORMAT_R32G32B32A32_FLOAT,
                             D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE);
            check(device->CreateRenderTargetView(t.Get(), nullptr, &buffers[i]));
            check(device->CreateShaderResourceView(t.Get(), nullptr, &samples[i]));
        }
    }
    bool control = false;
    auto draw = [&](int mode, bool analytic, UINT count, bool weighted = false, UINT tile = 0, bool surfaces = false) {
        bool casting = mode >= 7;
        regs[1].w = surfaces ? -1.f : 0.f;
        regs[0] = {casting ? float(tileSize) : float(width), casting ? float(tileSize) : float(height), 0, 0};
        ctx->UpdateSubresource(params.Get(), 0, nullptr, regs, 0, 0);
        D3D11_VIEWPORT viewport = {float((tile % tileColumns) * tileSize), float((tile / tileColumns) * tileSize),
                                   regs[0].x, regs[0].y, 0, 1};
        ctx->RSSetViewports(1, &viewport);
        ctx->IASetPrimitiveTopology(analytic ? D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP
                                             : D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx->VSSetShader(control ? shared.Get() : analytic ? strip.Get() : mesh.Get(), nullptr, 0);
        ctx->PSSetShader(control ? sharedPixel.Get() : analytic ? stripPixel.Get() : meshPixel.Get(), nullptr, 0);
        auto &rt = casting ? shadowTarget : target;
        auto &ds = casting ? shadowDsv : dsv;
        if (!casting && regs[156].w)
            ctx->PSSetShaderResources(1, 1, shadowSrv.GetAddressOf());
        ctx->OMSetRenderTargets(1, rt.GetAddressOf(), ds.Get());
        float black[4] = {};
        if (tile == 0) {
            ctx->ClearRenderTargetView(rt.Get(), black);
            ctx->ClearDepthStencilView(ds.Get(), D3D11_CLEAR_DEPTH, 1, 0);
        }
        bool wrap = mode == 5 || (mode == 2 && regs[3].w >= 3.1415925f);
        const UINT vertices = analytic ? (wrap ? 10 : 4) : 96;
        if (surfaces) {
            ID3D11RenderTargetView *targets[] = {buffers[0].Get(), buffers[1].Get()};
            ctx->ClearRenderTargetView(targets[0], black);
            ctx->ClearRenderTargetView(targets[1], black);
            ctx->OMSetRenderTargets(2, targets, ds.Get());
        }
        if (boxes && !analytic)
            ctx->DrawIndexedInstanced(boxIndices, count, 0, 0, 0);
        else
            ctx->DrawInstanced(vertices, count, 0, 0);
        if (surfaces) {
            ctx->OMSetRenderTargets(1, rt.GetAddressOf(), nullptr);
            ID3D11ShaderResourceView *inputs[] = {samples[0].Get(), samples[1].Get()};
            ctx->PSSetShaderResources(2, 2, inputs);
            regs[1].w = -2.f;
            ctx->UpdateSubresource(params.Get(), 0, nullptr, regs, 0, 0);
            ctx->DrawInstanced(3, 1, 0, 0);
            inputs[0] = inputs[1] = nullptr;
            ctx->PSSetShaderResources(2, 2, inputs);
            regs[1].w = 0;
        }
        if (weighted) {
            layers.begin(ds.Get());
            regs[1].w = 1;
            ctx->UpdateSubresource(params.Get(), 0, nullptr, regs, 0, 0);
            ctx->DrawInstanced(vertices, count, 0, 0);
            regs[1].w = 0;
            layers.resolve(rt.Get());
        }
        ID3D11ShaderResourceView *clear = nullptr;
        ctx->PSSetShaderResources(1, 1, &clear);
        ctx->OMSetRenderTargets(0, nullptr, nullptr);
    };
    if (omniMotion) {
        const auto side = argc == 5 ? stoul(argv[4]) : 1024;
        if (side != 512 && side != 1024 && side != 2048)
            throw runtime_error("Expected a moving Omni shadow resolution of 512, 1024 or 2048");
        tileSize = UINT(side);
        tileColumns = 3;
        shadow = texture(DXGI_FORMAT_R16G16B16A16_FLOAT,
                         D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE, 3 * tileSize, 2 * tileSize);
        shadowDepth = texture(DXGI_FORMAT_D32_FLOAT, D3D11_BIND_DEPTH_STENCIL, 3 * tileSize, 2 * tileSize);
        check(device->CreateRenderTargetView(shadow.Get(), nullptr, &shadowTarget));
        check(device->CreateShaderResourceView(shadow.Get(), nullptr, &shadowSrv));
        check(device->CreateDepthStencilView(shadowDepth.Get(), nullptr, &shadowDsv));
        compareMovingOmni(rounds, tileSize, tileColumns, regs, data, color.Get(), draw);
        return 0;
    }
    if (specular) {
        using DirectX::PackedVector::XMConvertHalfToFloat;
        regs[7].x = 4.f * 900.f / height;
        regs[157].w = .07f;
        regs[158] = {1, 0, 0, 1};
        regs[163] = {0, 0, 1, 0};
        regs[164] = {.02f, .02f, .02f, 0};
        const float pixelWorld = 2 * regs[3].w / height;
        regs[2].y = .5f * pixelWorld;
        array<double, 8> original{}, forward{}, deferred{};
        auto radiance = [&](const vector<uint64_t>& pixels, const vector<uint64_t>& reference) {
            double sum = 0;
            size_t covered = 0;
            for (size_t i = 0; i < pixels.size(); ++i) {
                if ((pixels[i] >> 48) != (reference[i] >> 48))
                    throw runtime_error("Specular filtering changed sphere coverage");
                if (!(pixels[i] >> 48))
                    continue;
                float red = XMConvertHalfToFloat(uint16_t(pixels[i]));
                if (!isfinite(red) || red < 0.f)
                    throw runtime_error("Invalid reflected radiance");
                sum += red;
                ++covered;
            }
            if (!covered)
                throw runtime_error("Empty specular fixture");
            return sum;
        };
        printf("phase,unfiltered,forward,deferred\n");
        for (size_t phase = 0; phase < original.size(); ++phase) {
            regs[2].x = pixelWorld * float(phase) / original.size();
            control = true;
            draw(0, true, 10);
            auto pixels = readLightPixels(color.Get());
            original[phase] = radiance(pixels, pixels);
            control = false;
            draw(0, true, 10);
            forward[phase] = radiance(readLightPixels(color.Get()), pixels);
            draw(0, true, 10, false, 0, true);
            deferred[phase] = radiance(readLightPixels(color.Get()), pixels);
            printf("%zu,%.8f,%.8f,%.8f\n", phase, original[phase], forward[phase], deferred[phase]);
            if (forward[phase] <= 0.0 ||
                abs(deferred[phase] - forward[phase]) > .04 * forward[phase])
                throw runtime_error("Deferred sphere footprint differs from forward lighting");
        }
        auto variation = [](const auto& values) {
            auto [least, greatest] = minmax_element(values.begin(), values.end());
            return (*greatest - *least) * values.size() / accumulate(values.begin(), values.end(), 0.0);
        };
        if (variation(forward) >= .25 * variation(original))
            throw runtime_error("Specular antialiasing did not stabilize the moving highlight");
        return 0;
    }
    bool failed = false;
    auto verify = [&](const char *name, int mode, Vec eye, Vec geometry, Vec up, float size,
                      bool expectCoverage = true) {
        regs[2] = eye;
        regs[3] = geometry;
        regs[4] = up;
        regs[7].x = size;
        regs[5] = mode >= 1 && mode <= 5 ? Vec{0, 0, -1, 0} : Vec{-geometry.z, 0, geometry.x, 0};
        bool surface = boxes && mode < 7;
        draw(mode, true, 10, false, 0, surface);
        auto pixels = surface ? boxSurfaces(samples[0].Get()) : vector<Vec>{};
        auto atlas = mode >= 7 ? readLightPixels(shadow.Get(), tileSize, tileSize) : vector<uint64_t>{};
        auto src = (mode >= 7 ? shadowDepth : depth).Get();
        D3D11_TEXTURE2D_DESC desc;
        src->GetDesc(&desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        ComPtr<ID3D11Texture2D> staging;
        check(device->CreateTexture2D(&desc, nullptr, &staging));
        ctx->CopyResource(staging.Get(), src);
        D3D11_MAPPED_SUBRESOURCE map;
        check(ctx->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &map));
        UINT hits = 0, mismatch = 0;
        double error = 0, position = 0, normal = 0, packing = 0, lightDepth = 0;
        for (UINT y = 0; y < desc.Height; ++y)
            for (UINT x = 0; x < desc.Width; ++x) {
                BoxSample box;
                double expected = reference(regs, mode, x, y, &box);
                float actual = reinterpret_cast<float *>((char *)map.pData + y * map.RowPitch)[x];
                if (!atlas.empty()) {
                    using DirectX::PackedVector::XMConvertHalfToFloat;
                    auto pixel = atlas[y * tileSize + x];
                    double opacity = XMConvertHalfToFloat(uint16_t(pixel >> 48));
                    if (opacity != (actual < 1 ? 1.0 : 0.0))
                        throw runtime_error("Depth and shadow coverage differ");
                    if (actual < 1) {
                        double stored = XMConvertHalfToFloat(uint16_t(pixel)) +
                                        XMConvertHalfToFloat(uint16_t(pixel >> 16)) / 2048.0;
                        if (!isfinite(stored))
                            throw runtime_error("Invalid atlas depth");
                        packing = max(packing, abs(stored - actual));
                        lightDepth = max(lightDepth, abs(stored - expected));
                    }
                }
                if (surface) {
                    auto p = pixels[y * width + x];
                    if ((actual < 1) != (p.w != 0))
                        throw runtime_error("Depth and surface coverage differ");
                    if (actual < 1 && expected < 1) {
                        auto dp = Vector{p.x,p.y,p.z} + box.world * -1;
                        auto dn = decodeBoxNormal(p.w) + box.normal * -1;
                        if (!isfinite(dp.dot(dp)) || !isfinite(dn.dot(dn)))
                            throw runtime_error("Invalid surface");
                        position = max(position, sqrt(dp.dot(dp)) / box.radius);
                        normal = max(normal, sqrt(dn.dot(dn)));
                    }
                }
                if ((actual < 1) != (expected < 1)) {
                    if (!mismatch++)
                        fprintf(stderr, "First mismatch at %u,%u: GPU %.9g, expected %.9g\n", x, y, actual,
                                expected);
                } else
                    error = max(error, abs(actual - expected));
                if (expected < 1)
                    ++hits;
                if (!isfinite(actual))
                    throw runtime_error("Non-finite depth");
            }
        ctx->Unmap(staging.Get(), 0);
        fprintf(stderr, "%s: %u covered pixels, %u mismatches, max depth error %.9g\n", name, hits, mismatch,
                error);
        if (surface)
            fprintf(stderr, "surface %s: position %.9g, normal %.9g\n", name, position, normal);
        if (!atlas.empty())
            fprintf(stderr, "atlas %s: packing %.9g, ray depth %.9g\n", name, packing, lightDepth);
        if ((hits > 0) != expectCoverage || mismatch || error > 0.00001 || position > .01 || normal > .01 ||
            packing > 0x1p-23 || lightDepth > 0.00001)
            failed = true;
    };
    Vec up = {0, 0, -1, 0}, axes = {1, 0, 0, 0}, cam = {0, 0, 0, 0.534f};
    if (boxes) orientBox(regs, rounded ? .35f : 0.f);
    verify("orthographic", 0, cam, {1, 0, 0, 2.67f}, up, 17);
    verify("perspective", 0, {.92f, -.41f, 0, .534f}, axes, up, 39);
    verify("rotated perspective", 0, {-3.2f, .15f, 1, .534f}, {.8f, 0, -.6f, 0}, up, 29);
    verify("tiny", 0, {-.00005f, -.00005f, 4.9f, .534f}, axes, up, .01f);
    verify("large", 0, {0, 0, -2295, .534f}, axes, up, 153210);
    verify("inside", 0, {0, 0, 5, .534f}, axes, up, 40);
    verify("crossing near", 0, {0, 0, 4.92f, .534f}, axes, up, 9);
    verify("room", 1, {0, 0, 0, -1}, {.55f, .61f, .17f, -.1f}, {0, 0, 0, 2}, 34);
    regs[111].w = 2;
    verify("cylinder seam", 2, {0, 0, 10, -2}, {3, 4, 0, float(pi)}, {}, 33);
    regs[106].w = .41f;
    verify("offset cylinder", 2, {.41f, 0, 0, -2}, {3, 4, .1f, 2.1f}, {}, 31);
    regs[106].w = regs[111].w = 0;
    verify("dome", 3, {0, -5, 5, -3}, {1, 0, 0, 0}, {}, 32);
    verify("210 degree dome", 4, {0, -4, 3, -4}, {1.4f, 0, 0, 0}, {}, 31);
    verify("panorama seam", 5, {0, 0, 10, -5}, {1, 0, 0, 0}, {}, 55);
    verify("directional", 7, {0, 0, -1, -7}, {1, 0, 0, 6}, {0, 1, 0, 12}, 55);
    verify("spot", 8, {0, 0, -1, -8}, {1, 0, 0, .7f}, {0, 1, 0, 12}, 51);
    verify("far omni face", 8, {-.72f, .29f, -2, -8}, {1, 0, 0, 1}, {0, 1, 0, 7.5f}, 47);
    verify("omni seam +Z", 8, {-.545f, 0, 4.5f, -8}, {1, 0, 0, 1}, {0, 1, 0, 7.5f}, 19);
    verify("omni seam +X", 8, {-.545f, 0, 4.5f, -8}, {0, 0, -1, 1}, {0, 1, 0, 7.5f}, 19);
    verify("omni near crossing", 8, {-.03f, 0, 4.92f, -8}, {1, 0, 0, 1}, {0, 1, 0, 7.5f}, 19);
    if (!boxes) {
        verify("omni near right edge", 8, {-.039f, 0, 4.982f, -8}, {1, 0, 0, 1}, {0, 1, 0, 2}, 5);
        verify("omni near left edge", 8, {.039f, 0, 4.982f, -8}, {1, 0, 0, 1}, {0, 1, 0, 2}, 5);
        verify("omni near behind face", 8, {-.075f, 0, 5.015f, -8}, {1, 0, 0, 1}, {0, 1, 0, 2}, 12);
    }
    verify("omni near outside", 8, {-8, 0, 4.98f, -8}, {1, 0, 0, 1}, {0, 1, 0, 12}, 19, false);
    if (boxes) {
        // Move at subpixel intervals in the size range used for the timing run.
        // Include axis-aligned orthographic rays with two zero components.
        regs[159] = {1, 0, 0, 1};
        regs[160] = {0, 1, 0, 0};
        regs[161] = {0, 0, 1, 0};
        for (int i = 0; i < 8; ++i) {
            double a = i * pi / 14;
            regs[159] = {float(cos(a)), 0, float(-sin(a)), 1};
            regs[161] = {float(sin(a)), 0, float(cos(a)), 0};
            auto pose = "turn-" + to_string(i);
            Vec eye = {float((i - 3) * .125 * 5.34 / height), .001f, 0, .534f};
            verify(pose.c_str(), 0, eye, {1, 0, 0, 2.67f}, up, 2);
        }
        orientBox(regs, rounded ? .35f : 0.f);
    }
    if (failed)
        throw runtime_error("Particle depth, normal or coverage mismatch");
    if (!boxes) {
        auto material = regs[158];
        regs[158] = {0, 1, 0, 0};
        regs[7].x = 75;
        for (float alpha : {0.f, 0.0001f, 0.01f, 0.25f, 0.5f, 0.75f, 0.99f, 1.f}) {
            regs[159].w = alpha;
            regs[2] = {0, 0, -1, -7};
            regs[3] = {1, 0, 0, 6};
            regs[4] = {0, 1, 0, 12};
            draw(7, true, 10);
            verifyLayer(shadow.Get(), regs, 7, alpha, 1);
            regs[2] = cam;
            regs[3] = {1, 0, 0, 2.67f};
            regs[4] = up;
            draw(0, true, 10, true);
            verifyLayer(color.Get(), regs, 0, alpha, 1);
        }
        regs[159].w = 0.99f;
        regs[101].w = 64;
        draw(0, true, 10, true);
        verifyLayer(color.Get(), regs, 0, 0.99f, 64);
        regs[101].w = 1;
        regs[159].w = 1;
        regs[158] = material;
        regs[7].y = mixed ? 0.4f : 0;
    }
    if (clusters) {
        compareLightGrids(argv[4], rounds, regs, color.Get(),
                          [&](bool surfaces) { draw(0, true, slots, false, 0, surfaces); }, deferred);
        return 0;
    }
    VolumeLayers haze;
    if (volume) {
        haze.prepare(regs, cloud);
        verifyHaze(regs, color.Get(), [&](UINT count, bool weighted) {
            ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx->VSSetShader(strip.Get(), nullptr, 0);
            ctx->PSSetShader(stripPixel.Get(), nullptr, 0);
            haze.render(regs, params.Get(), dsv.Get(), nullptr);
            draw(0, true, count, weighted, 0, true);
            haze.finish(regs);
        });
        if (cloud) {
            ctx->VSSetShader(strip.Get(), nullptr, 0);
            ctx->PSSetShader(stripPixel.Get(), nullptr, 0);
            verifyCloud(regs, haze, params.Get(), dsv.Get(), layers.add.Get());
        }
    }
    if (!rounds)
        return 0;
    if (spots) {
        tileSize = 1024;
        shadow = texture(DXGI_FORMAT_R16G16B16A16_FLOAT,
                         D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE, 2 * tileSize, tileSize);
        shadowDepth = texture(DXGI_FORMAT_D32_FLOAT, D3D11_BIND_DEPTH_STENCIL, 2 * tileSize, tileSize);
        check(device->CreateRenderTargetView(shadow.Get(), nullptr, &shadowTarget));
        check(device->CreateShaderResourceView(shadow.Get(), nullptr, &shadowSrv));
        check(device->CreateDepthStencilView(shadowDepth.Get(), nullptr, &shadowDsv));
        regs[158].w = 3;
        // The third light provides unshadowed directional fill.
        regs[168] = {0, 0, 0, 12};
        regs[169] = {0.6f, 0, 0.8f, 0};
        regs[170] = {.18f, .22f, .31f, 0};
    }
    regs[7].x = 2;
    auto query = [](D3D11_QUERY kind) {
        D3D11_QUERY_DESC desc = {kind, 0};
        ComPtr<ID3D11Query> q;
        check(device->CreateQuery(&desc, &q));
        return q;
    };
    auto window = query(D3D11_QUERY_TIMESTAMP_DISJOINT), start = query(D3D11_QUERY_TIMESTAMP),
         end = query(D3D11_QUERY_TIMESTAMP), stats = query(D3D11_QUERY_PIPELINE_STATISTICS);
    auto stamp = query(D3D11_QUERY_TIMESTAMP);
    auto deposit = query(D3D11_QUERY_TIMESTAMP);
    auto scatter = query(D3D11_QUERY_TIMESTAMP), prefix = query(D3D11_QUERY_TIMESTAMP);
    vector<uint64_t> forwardPixels;
    printf("%s\n", cloud ? "geometry,round,shadow_ms,density_ms,scatter_ms,prefix_ms,camera_ms,total_ms"
                        : volume ? "geometry,round,shadow_ms,scatter_ms,prefix_ms,camera_ms,total_ms"
                        : "geometry,round,shadow_ms,camera_ms,total_ms");
    // Sample one full sweep before warmup. Keep all CPU readbacks out of
    // the six warmup pairs and the subsequent timing run.
    for (int round = compareSpots && !contactTiming ? -14 : (volume || boxes ? -7 : -6); round < rounds; ++round)
        for (int j = 0; j < 2; ++j) {
            bool variant = round < -6 ? j == 1 : (round + j) % 2 != 0;
            bool analytic = variant || compareSpots || volume;
            control = (specialize || shadowOrder || kernel) && variant;
            bool hasHaze = cloud || (volume && variant);
            const char *name = specialize ? (variant ? "shared" : "sphere")
                : shadowOrder ? (variant ? "control" : "ordered")
                : kernel ? (variant ? "sixteen" : "nine")
                : contactTiming ? (variant ? "contact" : "fixed")
                : cloud ? (variant ? "cloud" : "haze")
                : volume ? (variant ? "haze" : "clear")
                : compareSpots ? (variant ? "deferred" : "forward") : (analytic ? "analytic" : boxes ? "indexed" : "mesh");
            if (round == -2)
                ctx->Begin(stats.Get());
            ctx->Begin(window.Get());
            ctx->End(start.Get());
            regs[156].w = 0;
            if (spots) {
                for (UINT tile = 0; tile < 2; ++tile) {
                    // Opposing beams sweep across the cloud. Both paths see
                    // identical transforms in a given pair of measured frames.
                    float angle = round < -6 ? -0.48f + (round + 14) * 0.7853981634f : 0.08f * round;
                    float x = (tile ? 2.5f : -2.5f) + 1.15f * sinf(angle + 1.6f * tile);
                    float dx = -x / sqrtf(25 + x * x), dz = 5 / sqrtf(25 + x * x);
                    regs[2] = {x, 0, 0, -8};
                    regs[3] = {dz, 0, -dx, 1};
                    regs[4] = {0, 1, 0, 12};
                    regs[5] = {dx, 0, dz, 0};
                    draw(8, analytic, instances, false, tile);
                    UINT light = 162 + 3 * tile;
                    regs[light] = {x, 0, 0, 12};
                    regs[light + 1] = {dx, 0, dz, float(2 | ((tile + 1) << 2))};
                    regs[light + 2] = tile ? Vec{2, 6, 12, sqrtf(0.5f)} : Vec{12, 6, 2, sqrtf(0.5f)};
                }
            } else {
                regs[2] = {0, 0, -1, -7};
                regs[3] = {1, 0, 0, 6};
                regs[4] = {0, 1, 0, 12};
                draw(7, analytic, slots);
                regs[163].w = 4;
            }
            ctx->End(stamp.Get());
            regs[2] = cam;
            regs[3] = {1, 0, 0, 2.67f};
            regs[4] = up;
            regs[5] = {0, 0, 1, 0};
            const unsigned softness = contactTiming ? 128u : 32u;
            regs[156].w = float(tileSize | ((spots ? 2 : 1) << 12) | (softness << 16));
            if (contactTiming && variant) regs[156].w = -regs[156].w;
            if (cloud && variant) {
                regs[145] = {32, 1, 0, 0};
                haze.deposit(regs, params.Get(), instances, layers.add.Get());
                ctx->End(deposit.Get());
            }
            if (hasHaze) {
                haze.render(regs, params.Get(), dsv.Get(), shadowSrv.Get(), scatter.Get());
                ctx->End(prefix.Get());
            }
            draw(0, analytic, instances, mixed, 0, boxes || volume || specialize || shadowOrder
                 || kernel || contactTiming || (compareSpots && variant));
            if (hasHaze)
                haze.finish(regs);
            ctx->End(end.Get());
            ctx->End(window.Get());
            if (round == -2)
                ctx->End(stats.Get());
            ctx->Flush();
            D3D11_QUERY_DATA_TIMESTAMP_DISJOINT timing;
            get(window.Get(), timing);
            UINT64 a, b, c;
            get(start.Get(), a);
            get(stamp.Get(), b);
            get(end.Get(), c);
            if (boxes && round == -7) {
                auto pixels = readLightPixels(color.Get());
                size_t lit = 0;
                for (auto pixel : pixels) {
                    for (int channel = 0; channel < 4; ++channel)
                        if (((pixel >> (16 * channel)) & 0x7c00) == 0x7c00)
                            throw runtime_error("Nonfinite box color");
                    if ((pixel >> 48) == 0x3c00 && (pixel & 0xffffffffffffull)) lit++;
                }
                fprintf(stderr, "%s lit: %zu opaque pixels\n", name, lit);
                if (lit < 1800000 || lit == pixels.size()) throw runtime_error("Empty or invalid boxes");
            }
            if (volume && round == -7) {
                if (!variant)
                    forwardPixels = readLightPixels(color.Get());
                else
                    verifyConcert(forwardPixels, readLightPixels(color.Get()), cloud);
            }
            if (compareSpots && round < -6) {
                if (!variant)
                    forwardPixels = readLightPixels(color.Get());
                else {
                    string pose = "shadowed-" + to_string(round + 14);
                    checkLightingError(pose.c_str(), forwardPixels, readLightPixels(color.Get()));
                }
            }
            if (round == -2) {
                D3D11_QUERY_DATA_PIPELINE_STATISTICS info;
                get(stats.Get(), info);
                fprintf(stderr, "%s: %llu vs, %llu ps\n", name, info.VSInvocations, info.PSInvocations);
                if (!info.PSInvocations)
                    throw runtime_error("Empty draw");
            }
            if (timing.Disjoint)
                throw runtime_error("Disjoint");
            double ms = 1000. / timing.Frequency;
            if (round >= 0 && volume) {
                UINT64 f = b, d = b, e = b;
                if (cloud && variant)
                    get(deposit.Get(), f);
                if (hasHaze) {
                    get(scatter.Get(), d);
                    get(prefix.Get(), e);
                }
                if (f < b || d < f || e < d || c < e)
                    throw runtime_error("Invalid volume timing");
                printf("%s,%d,%.6f,", name, round, (b-a)*ms);
                if (cloud) printf("%.6f,", (f-b)*ms);
                printf("%.6f,%.6f,%.6f,%.6f\n", (d-f)*ms, (e-d)*ms, (c-e)*ms, (c-a)*ms);
            } else if (round >= 0)
                printf("%s,%d,%.6f,%.6f,%.6f\n", name, round, (b - a) * ms, (c - b) * ms, (c - a) * ms);
        }
    return 0;
} catch (const exception &e) {
    fprintf(stderr, "%s\n", e.what());
    return 1;
}
