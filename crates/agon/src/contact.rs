//! Deterministic centered implement impact. Swing velocity is the face velocity at contact.

use crate::{BallSpec, ContactSpec, Fixed64, SportId, SportSpec, Vec3Fixed};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ImplementContact {
    pub velocity: Vec3Fixed,
    pub spin: Vec3Fixed,
    /// Recoil velocity of the effective face mass, useful for momentum and energy accounting.
    pub face_velocity: Vec3Fixed,
}

pub fn contact_racket(
    ball: &BallSpec,
    velocity: Vec3Fixed,
    spin: Vec3Fixed,
    swing: Vec3Fixed,
    normal: Vec3Fixed,
) -> Option<ImplementContact> {
    let spec = SportSpec::preset(SportId::TennisItf, None);
    contact_implement(ball, &spec.contact?, velocity, spin, swing, normal)
}

pub fn contact_paddle(
    ball: &BallSpec,
    velocity: Vec3Fixed,
    spin: Vec3Fixed,
    swing: Vec3Fixed,
    normal: Vec3Fixed,
) -> Option<ImplementContact> {
    let spec = SportSpec::preset(SportId::PickleballUsapa2026, None);
    contact_implement(ball, &spec.contact?, velocity, spin, swing, normal)
}

/// The face normal points from the implement toward the ball. Returns no impact for a
/// separating or grazing contact, a degenerate normal, or invalid mass/inertia.
pub fn contact_implement(
    ball: &BallSpec,
    implement: &ContactSpec,
    velocity: Vec3Fixed,
    spin: Vec3Fixed,
    swing: Vec3Fixed,
    normal: Vec3Fixed,
) -> Option<ImplementContact> {
    if ball.mass_kg <= Fixed64::ZERO
        || implement.effective_mass_kg <= Fixed64::ZERO
        || ball.inertia_factor <= Fixed64::ZERO
        || ball.radius_m <= Fixed64::ZERO
    {
        return None;
    }

    let normal_len = normal.norm();
    if normal_len <= Fixed64::EPSILON {
        return None;
    }
    let n = normal.div_scalar(normal_len);
    let relative = velocity - swing;
    let incoming = relative.dot(n);
    if incoming >= -Fixed64::EPSILON {
        return None;
    }

    // Solve the normal collision in the center-of-mass frame (Cross 2000, Eq. 22).
    // Work in ball velocity change units to avoid repeated conversion to momentum.
    let mass_ratio = ball.mass_kg / implement.effective_mass_kg;
    let normal_inv_mass = Fixed64::ONE + mass_ratio;
    let cor = implement.restitution.clamp(Fixed64::ZERO, Fixed64::ONE);
    let normal_dv = -(Fixed64::ONE + cor) * incoming / normal_inv_mass;

    // Tangential contact-point slip includes ball rotation and both bodies' translations.
    // Relax toward zero slip during finite dwell, subject to the Coulomb impulse cap.
    let r = ball.radius_m;
    let alpha = ball.inertia_factor;
    let surface_relative = relative + spin.cross(n.scale(-r));
    let slip = surface_relative - n.scale(surface_relative.dot(n));
    let slip_speed = slip.norm();
    let spin_lever = alpha * r;
    if spin_lever == Fixed64::ZERO {
        return None;
    }
    let mut tangent_dv = Vec3Fixed::ZERO;
    if slip_speed > Fixed64::EPSILON && implement.dwell_s > Fixed64::ZERO {
        let dwell = implement.dwell_s;
        let coupling = dwell / (dwell + implement.tangential_response_s.max(Fixed64::ZERO));
        let stick_dv = slip_speed / (normal_inv_mass + Fixed64::ONE / alpha);
        let cap = implement.friction.max(Fixed64::ZERO) * normal_dv;
        tangent_dv = slip
            .div_scalar(slip_speed)
            .scale(-(stick_dv * coupling).min(cap));
    }

    let dv = n.scale(normal_dv) + tangent_dv;
    Some(ImplementContact {
        velocity: velocity + dv,
        spin: spin - n.cross(tangent_dv).div_scalar(spin_lever),
        face_velocity: swing - dv.scale(mass_ratio),
    })
}
