//! Pose of the output camera. Match the authored guides in particle/geometry.ts.
use super::CameraNode;

pub(super) fn pose(camera: &CameraNode) -> ([f32; 3], [[f32; 3]; 3], f32) {
    let eye = camera.position.get();
    let eye = [eye.x, eye.y, eye.z];
    let target = camera.target_position.get();
    let [x, y, z] = [target.x - eye[0], target.y - eye[1], target.z - eye[2]];
    let horizontal = x.hypot(z);
    let distance = horizontal.hypot(y);
    // Keep a finite, deterministic forward axis if the target coincides with the eye.
    let yaw = if horizontal > 0.0 { x.atan2(z) } else { 0.0 };
    let pitch = if distance > 0.0 { y.atan2(horizontal) } else { 0.0 };
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let basis = [[cy, 0.0, -sy], [-sy * sp, cp, -cy * sp], [sy * cp, sp, cy * cp]];
    let (sp, cp) = camera.pan.get().rem_euclid(360.0).to_radians().sin_cos();
    let (st, ct) = camera.tilt.get().rem_euclid(360.0).to_radians().sin_cos();
    let yaw = |[x, y, z]: [f64; 3]| [cp * x + sp * z, y, cp * z - sp * x];
    let [right, up, forward] = basis.map(yaw);
    let next_forward = std::array::from_fn(|i| ct * forward[i] + st * up[i]);
    let next_up = std::array::from_fn(|i| ct * up[i] - st * forward[i]);
    let next_eye = std::array::from_fn(|i| (eye[i] + (basis[2][i] - next_forward[i]) * distance) as f32);
    (
        next_eye,
        [right, next_up, next_forward].map(|row| row.map(|v| v as f32)),
        distance as f32,
    )
}
