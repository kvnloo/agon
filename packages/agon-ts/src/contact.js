import { PADDLE_CONTACT, RACKET_CONTACT } from './equipment.js';

const add = ([ax, ay, az], [bx, by, bz]) => [ax + bx, ay + by, az + bz];
const sub = ([ax, ay, az], [bx, by, bz]) => [ax - bx, ay - by, az - bz];
const scale = ([x, y, z], a) => [x * a, y * a, z * a];
const dot = ([ax, ay, az], [bx, by, bz]) => ax * bx + ay * by + az * bz;
const cross = ([ax, ay, az], [bx, by, bz]) => [
  ay * bz - az * by,
  az * bx - ax * bz,
  ax * by - ay * bx,
];
const EPSILON = 1e-6;

/** Centered face impact for external motion or replay callers. Inputs are SI triples, with the
 * face normal pointing toward the ball. Returns null when the face and ball are separating. */
export function contactImplement(ball, implement, velocity, spin, swing, normal) {
  const { mass_kg: mass, radius_m: radius, inertia_factor: alpha } = ball;
  const { effective_mass_kg: faceMass, restitution, friction, dwell_s: dwell,
    tangential_response_s: response } = implement;
  const length = Math.hypot(...normal);
  if (!(mass > 0 && faceMass > 0 && radius > 0 && alpha > 0 && length > EPSILON)
      || ![mass, faceMass, radius, alpha, restitution, friction, dwell, response, length,
        ...velocity, ...spin, ...swing].every(Number.isFinite)) return null;

  const n = scale(normal, 1 / length);
  const relative = sub(velocity, swing);
  const incoming = dot(relative, n);
  if (incoming >= -EPSILON) return null;

  const massRatio = mass / faceMass;
  const invMass = 1 + massRatio;
  const cor = Math.min(1, Math.max(0, restitution));
  const normalDv = -(1 + cor) * incoming / invMass;
  const surfaceRelative = add(relative, cross(spin, scale(n, -radius)));
  const slip = sub(surfaceRelative, scale(n, dot(surfaceRelative, n)));
  const slipSpeed = Math.hypot(...slip);
  let tangentDv = [0, 0, 0];
  if (slipSpeed > EPSILON && dwell > 0) {
    const coupling = dwell / (dwell + Math.max(0, response));
    const stickDv = slipSpeed / (invMass + 1 / alpha);
    const cap = Math.max(0, friction) * normalDv;
    tangentDv = scale(slip, -Math.min(stickDv * coupling, cap) / slipSpeed);
  }

  const dv = add(scale(n, normalDv), tangentDv);
  return {
    velocity: add(velocity, dv),
    spin: sub(spin, scale(cross(n, tangentDv), 1 / (alpha * radius))),
    faceVelocity: sub(swing, scale(dv, massRatio)),
  };
}

export function contactRacket(ball, velocity, spin, swing, normal) {
  return contactImplement(ball, RACKET_CONTACT, velocity, spin, swing, normal);
}

export function contactPaddle(ball, velocity, spin, swing, normal) {
  return contactImplement(ball, PADDLE_CONTACT, velocity, spin, swing, normal);
}
