// Paired GPU timings with the same Omni position, geometry and lighting in each arm.
template <typename Draw>
void compareMovingOmni(int rounds, UINT side, UINT columns, Vec (&regs)[258],
                       const vector<Particle>& particles, ID3D11Texture2D* color, Draw draw) {
    if (rounds < 4)
        throw runtime_error("Moving Omni needs at least four poses");

    constexpr float range = 2.f;
    constexpr Vec faces[6][3] = {
        {{0, 0, -1, 1}, {0, 1, 0, range}, {1, 0, 0, 0}},
        {{0, 0, 1, 1}, {0, 1, 0, range}, {-1, 0, 0, 0}},
        {{1, 0, 0, 1}, {0, 0, -1, range}, {0, 1, 0, 0}},
        {{1, 0, 0, 1}, {0, 0, 1, range}, {0, -1, 0, 0}},
        {{1, 0, 0, 1}, {0, 1, 0, range}, {0, 0, 1, 0}},
        {{-1, 0, 0, 1}, {0, 1, 0, range}, {0, 0, -1, 0}},
    };
    auto query = [](D3D11_QUERY kind) {
        const D3D11_QUERY_DESC desc{kind, 0};
        ComPtr<ID3D11Query> result;
        check(device->CreateQuery(&desc, &result));
        return result;
    };
    auto window = query(D3D11_QUERY_TIMESTAMP_DISJOINT);
    auto stats = query(D3D11_QUERY_PIPELINE_STATISTICS);
    array<ComPtr<ID3D11Query>, 8> stamps;
    for (auto& stamp : stamps)
        stamp = query(D3D11_QUERY_TIMESTAMP);

    regs[7].x = 2;
    regs[156].w = float(side | (columns << 12) | (32u << 16));
    regs[164] = {3, 2.2f, 1.9f, 0};
    const float radius = regs[7].x * (2.67f / 450.f);
    auto position = [&](int pose) {
        double phase = pose * (2 * acos(-1.) / rounds);
        return Vec{float(2.4 * cos(phase)), float(1.35 * sin(phase)),
                   float(5 + .75 * sin(2 * phase)), -8};
    };
    auto cast = [&](Vec light, UINT face) {
        regs[2] = light;
        copy(begin(faces[face]), end(faces[face]), regs + 3);
        draw(8, true, slots, false, face, false);
    };
    auto camera = [&](Vec light, bool shadow) {
        regs[2] = {0, 0, 0, .534f};
        regs[3] = {1, 0, 0, 2.67f};
        regs[4] = {0, 0, -1, 0};
        regs[5] = {0, 0, 1, 0};
        regs[162] = {light.x, light.y, light.z, range};
        regs[163] = {0, 0, 0, shadow ? 5.f : 1.f};
        draw(0, true, slots, false, 0, true);
    };
    auto frame = [&](Vec light, bool shadow) {
        ctx->Begin(window.Get());
        ctx->End(stamps[0].Get());
        if (shadow) {
            for (UINT face = 0; face < size(faces); ++face) {
                cast(light, face);
                ctx->End(stamps[face + 1].Get());
            }
        }
        camera(light, shadow);
        ctx->End(stamps.back().Get());
        ctx->End(window.Get());
        ctx->Flush();
        D3D11_QUERY_DATA_TIMESTAMP_DISJOINT timing;
        get(window.Get(), timing);
        if (timing.Disjoint || timing.Frequency == 0)
            throw runtime_error("Moving Omni timestamps are disjoint");
        array<double, 8> times{};
        UINT64 start;
        get(stamps[0].Get(), start);
        for (size_t i = shadow ? 1 : stamps.size() - 1; i < stamps.size(); ++i) {
            UINT64 at;
            get(stamps[i].Get(), at);
            times[i] = (at - start) * 1000. / timing.Frequency;
        }
        return times;
    };

    for (int quadrant = 0; quadrant < 4; ++quadrant) {
        int pose = quadrant * rounds / 4;
        auto light = position(pose);
        camera(light, false);
        auto original = readLightPixels(color);
        for (UINT face = 0; face < size(faces); ++face)
            cast(light, face);
        camera(light, true);
        auto shaded = readLightPixels(color);
        size_t different = 0;
        uint64_t imageHash = 14695981039346656037ull;
        for (size_t i = 0; i < shaded.size(); ++i) {
            if ((shaded[i] >> 48) != (original[i] >> 48))
                throw runtime_error("Moving Omni shadows changed camera coverage");
            different += shaded[i] != original[i];
            imageHash = (imageHash ^ shaded[i]) * 1099511628211ull;
        }
        camera(light, false);
        if (different == 0 || readLightPixels(color) != original)
            throw runtime_error("Moving Omni shadows did not change and restore camera lighting");
        fprintf(stderr, "pose %d changed %zu pixels and restored exactly, shadowed hash %016llx\n",
                pose, different, imageHash);
    }

    printf("pose,unshadowed_ms,shadowed_ms,atlas_ms,shadowed_camera_ms,+x_ms,-x_ms,+y_ms,-y_ms,+z_ms,-z_ms\n");
    for (int pose = -8; pose < rounds; ++pose) {
        auto light = position(pose);
        const bool reversed = pose % 2 != 0;
        auto first = frame(light, reversed);
        auto second = frame(light, !reversed);
        const auto& unshadowed = reversed ? second : first;
        const auto& shadowed = reversed ? first : second;
        if (pose >= 0) {
            printf("%d,%.5f,%.5f,%.5f,%.5f", pose, unshadowed.back(), shadowed.back(),
                   shadowed[6], shadowed.back() - shadowed[6]);
            for (size_t face = 0; face < size(faces); ++face)
                printf(",%.5f", shadowed[face + 1] - shadowed[face]);
            putchar('\n');
        }
    }

    // Collect pipeline counters separately so statistics queries cannot affect the timing samples.
    printf("pose,face,admitted_bounds,vs_invocations,clip_primitives,ps_invocations\n");
    for (int pose = 0; pose < rounds; ++pose) {
        auto light = position(pose);
        array<UINT, 6> admitted{};
        for (size_t i = 9; i < particles.size(); ++i) {
            const auto p = particles[i].position;
            Vec relative{p.x - light.x, p.y - light.y, p.z - light.z, 0};
            const float allowed = range + radius;
            if (relative.x * relative.x + relative.y * relative.y + relative.z * relative.z > allowed * allowed)
                continue;
            auto dot = [&](Vec axis) { return axis.x * relative.x + axis.y * relative.y + axis.z * relative.z; };
            for (UINT face = 0; face < size(faces); ++face) {
                float depth = dot(faces[face][2]);
                float edge = depth + radius * sqrtf(2.f);
                if (depth + radius > .005f && depth - radius < range &&
                    abs(dot(faces[face][0])) <= edge && abs(dot(faces[face][1])) <= edge)
                    ++admitted[face];
            }
        }
        for (UINT face = 0; face < size(faces); ++face) {
            ctx->Begin(stats.Get());
            cast(light, face);
            ctx->End(stats.Get());
            D3D11_QUERY_DATA_PIPELINE_STATISTICS result;
            get(stats.Get(), result);
            printf("%d,%u,%u,%llu,%llu,%llu\n", pose, face, admitted[face], result.VSInvocations,
                   result.CPrimitives, result.PSInvocations);
        }
    }
}
