// The reference brackets the minimum distance to an inner cube, then
// bisects the surface crossing in double precision. It does not use the
// shader's per-interval quadratic intersection or projected bounds.
struct BoxSample {
    Vector world{}, normal{};
    double radius = 0;
};

static double boxReference(Vec *regs, Vector origin, Vector ray, double nearZ, double radius, BoxSample *sample) {
    auto x = regs[159], y = regs[160], z = regs[161];
    auto local = [=](Vector p) {
        return Vector{p.dot({x.x,x.y,x.z}), p.dot({y.x,y.y,y.z}), p.dot({z.x,z.y,z.z})};
    };
    auto o = local(origin), v = local(ray);
    double lo = nearZ, hi = 1e30;
    auto slab = [&](double a, double b) {
        if (b == 0) return abs(a) <= radius;
        double l = (-radius - a) / b, h = (radius - a) / b;
        lo = max(lo, min(l, h));
        hi = min(hi, max(l, h));
        return lo <= hi;
    };
    if (!slab(o.x,v.x) || !slab(o.y,v.y) || !slab(o.z,v.z)) return -1;
    double bevel = regs[156].z * radius, core = radius - bevel;
    auto delta = [&](double t) {
        auto p = o + v * t;
        return Vector{p.x - clamp(p.x,-core,core), p.y - clamp(p.y,-core,core), p.z - clamp(p.z,-core,core)};
    };
    auto distanceSquared = [&](double t) {
        auto q = delta(t);
        return q.dot(q);
    };
    double hit;
    Vector n;
    if (bevel == 0) {
        hit = lo == nearZ ? hi : lo;
        auto p = o + v * hit;
        if (abs(p.x) >= max(abs(p.y),abs(p.z))) n = {copysign(1.,p.x),0,0};
        else if (abs(p.y) >= abs(p.z)) n = {0,copysign(1.,p.y),0};
        else n = {0,0,copysign(1.,p.z)};
    } else {
        const double square = bevel * bevel;
        double a = lo, b = hi;
        if (lo == nearZ && distanceSquared(lo) < square) {
            // Search outward from the near plane.
            swap(a,b);
        } else if (distanceSquared(lo) <= square * (1 + 1e-10)) {
            b = a;
        } else {
            // Find the closest approach to the core along the ray.
            for (int i = 0; i < 38; ++i) {
                double m = .5 * (a + b);
                if (delta(m).dot(v) > 0) b = m;
                else a = m;
            }
            if (distanceSquared(b) > square) return -1;
            a = lo;
        }
        if (a != b) {
            for (int i = 0; i < 40; ++i) {
                double m = .5 * (a + b);
                if (distanceSquared(m) > square) a = m;
                else b = m;
            }
        }
        hit = b;
        n = delta(hit).unit();
    }
    if (sample) {
        sample->world = origin + ray * hit + Vector{0,0,5};
        sample->normal = Vector{x.x,x.y,x.z} * n.x + Vector{y.x,y.y,y.z} * n.y + Vector{z.x,z.y,z.z} * n.z;
        sample->radius = radius;
    }
    return hit;
}

static Vector decodeBoxNormal(float packed) {
    UINT bits;
    memcpy(&bits, &packed, sizeof(bits));
    bits -= 0x00800000;
    double x = (int(bits & 32767) - 16383) / 16383., y = (int(bits >> 15) - 16383) / 16383.;
    double z = 1. - abs(x) - abs(y);
    Vector n = z < 0 ? Vector{copysign(1.-abs(y), x),copysign(1.-abs(x), y),z} : Vector{x,y,z};
    return n.unit();
}

// Read the real deferred surface attachment before the lighting pass
// can hide errors in position, normal, or the coverage bit.
static vector<Vec> boxSurfaces(ID3D11ShaderResourceView *view) {
    ComPtr<ID3D11Resource> resource;
    view->GetResource(&resource);
    ComPtr<ID3D11Texture2D> texture, copy;
    check(resource.As(&texture));
    D3D11_TEXTURE2D_DESC desc;
    texture->GetDesc(&desc);
    if (desc.Format != DXGI_FORMAT_R32G32B32A32_FLOAT || desc.Width != width || desc.Height != height)
        throw runtime_error("Wrong surface attachment");
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    check(device->CreateTexture2D(&desc, nullptr, &copy));
    ctx->CopyResource(copy.Get(), texture.Get());
    D3D11_MAPPED_SUBRESOURCE map;
    check(ctx->Map(copy.Get(), 0, D3D11_MAP_READ, 0, &map));
    vector<Vec> result(width * height);
    for (UINT y = 0; y < height; ++y)
        memcpy(&result[y * width], (char *)map.pData + y * map.RowPitch, width * sizeof(Vec));
    ctx->Unmap(copy.Get(), 0);
    return result;
}

static void orientBox(Vec *regs, float bevel) {
    regs[156].x = 2;
    regs[156].z = bevel;
    // Rotate about X and Y. Both 3:4:5 triangles give unit axes.
    regs[159] = {.8f, 0, -.6f, 1};
    regs[160] = {.36f, .8f, .48f, 0};
    regs[161] = {.48f, -.6f, .64f, 0};
}

// Use the original mesh shader with the first vertex ID at each unique
// face-grid point. This retains flat face normals while sharing the two
// triangles' corners and any adjacent bevel cells on the same face.
static UINT bindBoxIndices(bool rounded) {
    UINT divisions = rounded ? 3 : 1;
    UINT n = divisions + 1;
    vector<UINT> first(6 * n * n, UINT_MAX), indices;
    UINT corners[] = {0, 1, n, n, 1, n + 1};
    for (UINT face = 0; face < 6; ++face)
        for (UINT y = 0; y < divisions; ++y)
            for (UINT x = 0; x < divisions; ++x)
                for (auto corner : corners) {
                    UINT &id = first[(face * n + y) * n + x + corner];
                    if (id == UINT_MAX) id = UINT(indices.size());
                    indices.push_back(id);
                }
    if (find(first.begin(), first.end(), UINT_MAX) != first.end())
        throw runtime_error("Incomplete cube indices");
    D3D11_BUFFER_DESC b = {UINT(indices.size() * sizeof(UINT)), D3D11_USAGE_IMMUTABLE, D3D11_BIND_INDEX_BUFFER};
    D3D11_SUBRESOURCE_DATA init = {indices.data()};
    ComPtr<ID3D11Buffer> buffer;
    check(device->CreateBuffer(&b, &init, &buffer));
    ctx->IASetIndexBuffer(buffer.Get(), DXGI_FORMAT_R32_UINT, 0);
    fprintf(stderr, "indexed: %zu vertices, %zu indices per box\n", first.size(), indices.size());
    return UINT(indices.size());
}
