/*{
  "ISFVSN": "2",
  "INPUTS": [
    {"NAME":"sourceImage", "TYPE":"image"},
    {"NAME":"mode", "TYPE":"long", "DEFAULT":0},
    {"NAME":"threshold", "TYPE":"float", "DEFAULT":0.021, "MIN":0.0, "MAX":0.12},
    {"NAME":"blur", "TYPE":"float", "DEFAULT":1.25, "MIN":0.0, "MAX":5.0},
    {"NAME":"strength", "TYPE":"float", "DEFAULT":1.35, "MIN":0.0, "MAX":6.0}
  ],
  "PASSES": [
    {"TARGET":"flowWork", "WIDTH":384, "HEIGHT":216, "FLOAT":true},
    {"TARGET":"frameStatus", "WIDTH":1, "HEIGHT":1, "FLOAT":true, "PERSISTENT":true},
    {"TARGET":"trackedFlow", "WIDTH":192, "HEIGHT":108, "FLOAT":true, "PERSISTENT":true},
    {"TARGET":"historyLuma", "WIDTH":384, "HEIGHT":216, "FLOAT":true, "PERSISTENT":true},
    {"TARGET":"flowWork", "WIDTH":192, "HEIGHT":108, "FLOAT":true},
    {}
  ]
}*/

const float nominalRate = 60.0;

float sourceLuma(vec2 uv) {
    vec4 color = IMG_NORM_PIXEL(sourceImage, clamp(uv, 0.0, 1.0));
    return sqrt(clamp(dot(color.rgb, vec3(0.2126, 0.7152, 0.0722)) * color.a, 0.0, 1.0));
}

float filteredLuma(vec2 uv) {
    vec2 d = 0.55 / RENDERSIZE;
    return 0.25 * (sourceLuma(uv - d) + sourceLuma(uv + d)
        + sourceLuma(uv + vec2(d.x, -d.y)) + sourceLuma(uv + vec2(-d.x, d.y)));
}

vec2 safeUV(vec2 uv, vec2 size) {
    vec2 halfCell = 0.5 / size;
    return clamp(uv, halfCell, 1.0 - halfCell);
}

float currentAt(vec2 uv, vec2 size) {
    return IMG_NORM_PIXEL(flowWork, safeUV(uv, size)).r;
}

float renderInterval() {
    return clamp(TIMEDELTA, 1.0 / 240.0, 0.25);
}

// RGB stores duplicate age, the typical source frame interval, and the most
// recent interval (zero for a repeat, negative for a reset). Opaque passes
// keep the signed data channels independent of alpha handling.
vec3 observeFrame() {
    vec3 last = IMG_NORM_PIXEL(frameStatus, vec2(0.5)).rgb;
    if (FRAMEINDEX == 0 || last.y <= 0.0) return vec3(0.0, 1.0 / 30.0, -1.0);
    float elapsed = last.x + renderInterval();
    vec2 size = IMG_SIZE(flowWork);
    float sum = 0.0;
    float largest = 0.0;
    for (int i = 0; i < 96; ++i) {
        vec2 sampleUV = (vec2(float(i % 12), float(i / 12)) + 0.5) / vec2(12.0, 8.0);
        vec2 uv = (floor(sampleUV * size) + 0.5) / size;
        float difference = abs(currentAt(uv, size) - IMG_NORM_PIXEL(historyLuma, uv).r);
        sum += difference;
        largest = max(largest, difference);
    }
    if (largest <= 0.00008) return vec3(min(elapsed, 0.5), last.y, 0.0);
    if (elapsed > 0.23 || sum > 96.0 * 0.24) return vec3(0.0, 1.0 / 30.0, -1.0);
    float interval = clamp(elapsed, 1.0 / 120.0, 0.18);
    return vec3(0.0, mix(last.y, interval, 0.54), interval);
}

vec3 lumaAndGradient(vec2 uv) {
    vec2 dx = vec2(1.5 / RENDERSIZE.x, 0.0);
    vec2 dy = vec2(0.0, 1.5 / RENDERSIZE.y);
    return vec3(currentAt(uv, RENDERSIZE),
        (currentAt(uv + dx, RENDERSIZE) - currentAt(uv - dx, RENDERSIZE)) / 3.0,
        (currentAt(uv + dy, RENDERSIZE) - currentAt(uv - dy, RENDERSIZE)) / 3.0);
}

// Track a patch from coarse to fine. Each iteration fits a local exposure
// gain and offset before solving for displacement.
vec3 measureFlow(vec2 uv, float dt, vec3 previous) {
    vec2 size = IMG_SIZE(flowWork);
    vec2 flowScale = RENDERSIZE / size;
    vec2 shift = vec2(0.0);
    float unwarpedError = 0.0;
    float strengthOfMatch = 0.0;
    float noise = max(0.0025, 0.52 * threshold);
    vec2 prediction = previous.xy * (nominalRate * dt) / flowScale;
    prediction *= min(1.0, 18.0 / max(length(prediction), 0.001));

    for (int level = 0; level < 4; ++level) {
        vec2 spacing = (level == 2 ? 3.0 : 6.0) / size;
        vec2 query = shift;
        if (level == 1) query = mix(shift, prediction, 0.68 * smoothstep(0.18, 0.64, previous.z));
        vec2 sumLuma = vec2(0.0);
        vec3 sumProducts = vec3(0.0);
        vec2 sumGradient = vec2(0.0);
        vec2 gradientPrevious = vec2(0.0);
        vec2 gradientCurrent = vec2(0.0);
        vec3 tensor = vec3(0.0);
        for (int i = 0; i < 9; ++i) {
            vec2 p = uv + vec2(float(i % 3 - 1), float(i / 3 - 1)) * spacing;
            float current = currentAt(p, size);
            vec3 history = IMG_NORM_PIXEL(historyLuma, safeUV(p - query / size, size)).rgb;
            float old = history.x;
            vec2 gradient = history.yz;
            sumLuma += vec2(old, current);
            sumProducts += vec3(old * old, current * current, old * current);
            sumGradient += gradient;
            gradientPrevious += gradient * old;
            gradientCurrent += gradient * current;
            tensor += vec3(gradient.x * gradient.x, gradient.x * gradient.y, gradient.y * gradient.y);
        }

        sumProducts -= vec3(sumLuma.x * sumLuma.x, sumLuma.y * sumLuma.y, sumLuma.x * sumLuma.y) / 9.0;
        float previousVariance = max(sumProducts.x, 0.000001);
        float currentVariance = max(sumProducts.y, 0.0);
        float covariance = sumProducts.z;
        float gain = clamp(covariance / previousVariance, 0.38, 2.7);
        float error = max(0.0, currentVariance - 2.0 * gain * covariance + gain * gain * previousVariance) / 9.0;
        float detail = smoothstep(0.000012, 0.00030, min(previousVariance, currentVariance));
        if (level == 0) {
            unwarpedError = error;
            if (error <= noise * noise || detail < 0.015) return vec3(0.0);
        }
        if (level == 3) {
            vec2 past = uv - shift / size;
            if (any(lessThan(past, vec2(0.0))) || any(greaterThan(past, vec2(1.0)))) return vec3(0.0);
            float improvement = 1.0 - error / max(unwarpedError, 0.000001);
            vec2 rate = shift * flowScale / (nominalRate * dt);
            float minimumSpeed = 2.7 + 105.0 * threshold;
            float confidence = smoothstep(0.13, 0.60, improvement)
                * smoothstep(noise, noise * 2.15, sqrt(unwarpedError))
                * smoothstep(minimumSpeed, 1.9 * minimumSpeed, nominalRate * length(rate))
                * strengthOfMatch * detail;
            rate *= min(1.0, 2.0 / max(length(rate), 0.0001));
            return vec3(rate * smoothstep(0.05, 0.65, confidence), confidence);
        }
        if (level == 1 && error > unwarpedError) continue;

        // Remove the exposure terms from the gradient tensor. Its smaller
        // eigenvalue downweights patches that only constrain one direction.
        gradientPrevious -= sumGradient * sumLuma.x / 9.0;
        gradientCurrent -= sumGradient * sumLuma.y / 9.0;
        tensor -= vec3(sumGradient.x * sumGradient.x, sumGradient.x * sumGradient.y, sumGradient.y * sumGradient.y) / 9.0;
        tensor -= vec3(gradientPrevious.x * gradientPrevious.x, gradientPrevious.x * gradientPrevious.y,
                       gradientPrevious.y * gradientPrevious.y) / previousVariance;
        tensor.xz = max(tensor.xz, vec2(0.0));
        float eigenvalue = 0.5 * (tensor.x + tensor.z - length(vec2(tensor.x - tensor.z, 2.0 * tensor.y)));
        float quality = smoothstep(0.000016, 0.00026, eigenvalue);
        strengthOfMatch = max(strengthOfMatch, quality);
        tensor.xz += vec2(0.00009);
        vec2 rhs = (gradientCurrent - gain * gradientPrevious) / gain;
        float determinant = max(tensor.x * tensor.z - tensor.y * tensor.y, 0.00000002);
        vec2 delta = vec2(tensor.y * rhs.y - tensor.z * rhs.x, tensor.y * rhs.x - tensor.x * rhs.y) / determinant;
        float limit = level == 0 ? 8.0 : (level == 1 ? 5.0 : 2.8);
        shift = query + delta * min(1.0, limit / max(length(delta), 0.0001)) * quality;
    }
    return vec3(0.0);
}

vec3 stabilizeFlow(vec2 uv, vec3 status) {
    if (status.z < 0.0) return vec3(0.0);
    vec3 previous = IMG_NORM_PIXEL(trackedFlow, uv).rgb;
    if (status.z == 0.0) {
        float hold = clamp(1.3 * status.y + 0.012, 0.033, 0.145);
        return status.x <= hold ? previous : previous * exp(-renderInterval() / 0.061);
    }
    vec3 detected = measureFlow(uv, status.z, previous);
    float tau = mix(0.057, 0.018, smoothstep(0.12, 0.67, detected.z));
    if (detected.z < 0.035) tau = 0.070;
    float blend = 1.0 - exp(-status.z / tau);
    if (dot(detected.xy, previous.xy) < 0.0 && detected.z < 0.44) {
        detected.xy *= smoothstep(0.1, 0.44, detected.z);
        blend = min(blend, 0.48);
    }
    return mix(previous, detected, blend);
}

vec2 coherentFlow(vec2 uv) {
    vec2 center = IMG_NORM_PIXEL(trackedFlow, uv).xy;
    float speed = length(center);
    bool hasCenter = speed >= 0.008;
    if (!hasCenter && blur <= 0.0) return vec2(0.0);

    vec2 blended = 2.0 * center;
    float support = 0.0;
    float magnitudeSum = 0.0;
    for (int y = -1; y <= 1; ++y) {
        for (int x = -1; x <= 1; ++x) {
            if (x == 0 && y == 0) continue;
            vec2 at = uv + vec2(float(x), float(y)) / RENDERSIZE;
            if (any(lessThan(at, vec2(0.0))) || any(greaterThan(at, vec2(1.0)))) continue;
            vec2 neighbor = IMG_NORM_PIXEL(trackedFlow, at).xy;
            float neighborSpeed = length(neighbor);
            float weight = smoothstep(0.06, 0.24, neighborSpeed);
            if (hasCenter) {
                float agreement = dot(neighbor, center) / max(neighborSpeed * speed, 0.00001);
                float matchSpeed = min(speed, neighborSpeed) / max(speed, neighborSpeed);
                weight = smoothstep(0.12, 0.60, matchSpeed) * smoothstep(0.35, 0.90, agreement);
            }
            blended += neighbor * weight;
            magnitudeSum += neighborSpeed * weight;
            support += weight;
        }
    }
    float blurMix = blur / (1.0 + blur);
    if (!hasCenter) {
        float consistency = length(blended) / max(magnitudeSum, 0.0001);
        float fill = smoothstep(2.1, 4.6, support) * smoothstep(0.72, 0.94, consistency);
        return fill * blurMix * blended / max(support, 1.0);
    }
    float accepted = smoothstep(1.15, 3.55, support);
    if (accepted <= 0.0) return vec2(0.0);
    vec2 nearFlow = blended / (2.0 + support);
    if (blur <= 0.0) return nearFlow * accepted;
    vec2 wide = 2.0 * nearFlow;
    float wideWeight = 2.0;
    for (int i = 0; i < 4; ++i) {
        vec2 axis = vec2(i < 2 ? -1.0 : 1.0, i % 2 == 0 ? -1.0 : 1.0);
        vec2 at = safeUV(uv + axis * (0.8 + 0.65 * blur) / RENDERSIZE, RENDERSIZE);
        vec2 neighbor = IMG_NORM_PIXEL(trackedFlow, at).xy;
        float neighborSpeed = length(neighbor);
        float agreement = dot(neighbor, center) / max(neighborSpeed * speed, 0.00001);
        float matchSpeed = min(speed, neighborSpeed) / max(speed, neighborSpeed);
        float weight = smoothstep(0.40, 0.90, agreement) * smoothstep(0.10, 0.48, matchSpeed);
        wide += weight * neighbor;
        wideWeight += weight;
    }
    return accepted * mix(nearFlow, wide / wideWeight, blurMix);
}

void main() {
    vec2 uv = isf_FragNormCoord;
    if (PASSINDEX == 0) {
        gl_FragColor = vec4(filteredLuma(uv), 0.0, 0.0, 1.0);
    } else if (PASSINDEX == 1) {
        gl_FragColor = vec4(observeFrame(), 1.0);
    } else if (PASSINDEX == 2) {
        gl_FragColor = vec4(stabilizeFlow(uv, IMG_NORM_PIXEL(frameStatus, vec2(0.5)).rgb), 1.0);
    } else if (PASSINDEX == 3) {
        float newFrame = IMG_NORM_PIXEL(frameStatus, vec2(0.5)).z;
        vec3 history = newFrame == 0.0 ? IMG_NORM_PIXEL(historyLuma, uv).rgb : lumaAndGradient(uv);
        gl_FragColor = vec4(history, 1.0);
    } else if (PASSINDEX == 4) {
        // The luma pass is no longer needed. Reuse its binding for the resolved field.
        gl_FragColor = vec4(coherentFlow(uv), 0.0, 1.0);
    } else {
        vec2 flow = IMG_NORM_PIXEL(flowWork, uv).xy * strength;
        if (mode == 1) {
            vec2 displacement = flow * (0.035 * nominalRate) / IMG_SIZE(flowWork);
            gl_FragColor = IMG_NORM_PIXEL(sourceImage, clamp(uv - displacement, 0.0, 1.0));
        } else {
            float speed = length(flow);
            float direction = speed > 0.00001 ? atan(flow.y, flow.x) / 6.28318530718 : 0.0;
            vec3 wheel = clamp(abs(fract(direction + vec3(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0, 0.0, 1.0);
            float brightness = smoothstep(0.035, 0.32, speed) * (1.0 - exp(-0.9 * speed));
            gl_FragColor = vec4(wheel * brightness, IMG_NORM_PIXEL(sourceImage, uv).a);
        }
    }
}
