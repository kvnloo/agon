"""Zero-dependency Python ctypes binding to Agon's native Rust C-ABI (`libagon`).

Enables Python sports-analytics, video-to-twin CV fitting, and RL/Monte-Carlo rollouts
to run Agon's deterministic Q32.32 physics & 45M+ steps/sec multi-core work-stealing batches
directly from Python with zero PyO3 wheel compilation overhead.
"""

from __future__ import annotations

import ctypes
import os
import platform
from pathlib import Path
from typing import Tuple

SPORT_TENNIS_ITF = 0
SPORT_PICKLEBALL_2026 = 1
SPORT_SOCCER_FIFA = 2
SPORT_FOOTBALL_NFL = 3
SPORT_BASKETBALL_NBA_FIBA = 4
SPORT_PADEL_FIP = 5
SPORT_TABLE_TENNIS_ITTF = 6
SPORT_VOLLEYBALL_FIVB = 7
SPORT_BADMINTON_BWF = 8
SPORT_BASEBALL_MLB = 9
SPORT_GOLF_USGA = 10

SURFACE_DEFAULT = 255
SURFACE_TENNIS_HARD = 0
SURFACE_TENNIS_CLAY = 1
SURFACE_TENNIS_GRASS = 2
SURFACE_PADEL_TURF = 9
SURFACE_TABLE_TENNIS_WOOD = 10
SURFACE_VOLLEYBALL_HARDWOOD = 11
SURFACE_BADMINTON_SYNTHETIC = 12
SURFACE_BASEBALL_GRASS_DIRT = 13
SURFACE_GOLF_FAIRWAY_GREEN = 14

COLLISION_WALL_GLASS = 9
COLLISION_WALL_MESH = 10


class AgonStepSummary(ctypes.Structure):
    _fields_ = [
        ("tick", ctypes.c_uint64),
        ("state_hash", ctypes.c_uint64),
        ("ball_pos", ctypes.c_double * 3),
        ("ball_vel", ctypes.c_double * 3),
        ("collision_kind", ctypes.c_uint8),
        ("bounced_ground", ctypes.c_uint8),
        ("bounce_in_bounds", ctypes.c_uint8),
        ("crossed_net", ctypes.c_uint8),
        ("scored_side", ctypes.c_int8),
        ("shot_points", ctypes.c_uint8),
        ("athlete_struck", ctypes.c_uint8),
        ("sweet_spot_strike", ctypes.c_uint8),
    ]


class AgonTeamTelemetry(ctypes.Structure):
    _fields_ = [
        ("ball_carrier_id", ctypes.c_uint8),
        ("athlete_contacts", ctypes.c_uint8),
        ("pass_released_by", ctypes.c_uint8),
        ("pass_receiver_id", ctypes.c_uint8),
        ("pass_completed", ctypes.c_uint8),
        ("pass_intercepted", ctypes.c_uint8),
        ("pass_incomplete", ctypes.c_uint8),
        ("offside_detected", ctypes.c_uint8),
        ("offside_athlete_id", ctypes.c_uint8),
        ("offside_team", ctypes.c_uint8),
        ("tackle_contact", ctypes.c_uint8),
        ("tackler_id", ctypes.c_uint8),
        ("tackled_id", ctypes.c_uint8),
        ("rebound_athlete_id", ctypes.c_uint8),
        ("rebound_offensive", ctypes.c_uint8),
        ("rebound_defensive", ctypes.c_uint8),
        ("screen_contact", ctypes.c_uint8),
        ("screen_legal", ctypes.c_uint8),
        ("screener_id", ctypes.c_uint8),
        ("screened_id", ctypes.c_uint8),
        ("_reserved", ctypes.c_uint8 * 4),
        ("tackle_spot_x", ctypes.c_double),
        ("offside_line_team0_x", ctypes.c_double),
        ("offside_line_team1_x", ctypes.c_double),
    ]


class AgonHardwareProfile(ctypes.Structure):
    _fields_ = [
        ("arch_id", ctypes.c_uint8),
        ("simd_tier", ctypes.c_uint8),
        ("accelerator", ctypes.c_uint8),
        ("unified_memory", ctypes.c_uint8),
        ("logical_cores", ctypes.c_uint16),
        ("cache_line_bytes", ctypes.c_uint16),
        ("preferred_soa_tile", ctypes.c_uint16),
    ]


class AgonTennisState(ctypes.Structure):
    _fields_ = [
        ("phase", ctypes.c_uint8),
        ("points_0", ctypes.c_uint8),
        ("points_1", ctypes.c_uint8),
        ("games_0", ctypes.c_uint8),
        ("games_1", ctypes.c_uint8),
        ("sets_0", ctypes.c_uint8),
        ("sets_1", ctypes.c_uint8),
        ("in_tiebreak", ctypes.c_uint8),
        ("server_team", ctypes.c_uint8),
        ("winner", ctypes.c_uint8),
        ("state_changed", ctypes.c_uint8),
        ("state_hash", ctypes.c_uint64),
    ]


PICKLEBALL_NVZ_MOMENTUM_ENTRY = 11
PICKLEBALL_NVZ_MOMENTUM_REESTABLISHED = 12


class AgonPickleballEvent(ctypes.Structure):
    _fields_ = [
        ("kind", ctypes.c_uint8),
        ("player_id", ctypes.c_uint8),
        ("team", ctypes.c_uint8),
        ("side", ctypes.c_uint8),
        ("in_nvz", ctypes.c_uint8),
        ("in_bounds", ctypes.c_uint8),
        ("fault_reason", ctypes.c_uint8),
        ("_reserved", ctypes.c_uint8),
        ("pos_x", ctypes.c_double),
        ("pos_z", ctypes.c_double),
    ]


class AgonPickleballState(ctypes.Structure):
    _fields_ = [
        ("phase", ctypes.c_uint8),
        ("score_0", ctypes.c_uint8),
        ("score_1", ctypes.c_uint8),
        ("games_0", ctypes.c_uint8),
        ("games_1", ctypes.c_uint8),
        ("serving_team", ctypes.c_uint8),
        ("server_number", ctypes.c_uint8),
        ("active_server", ctypes.c_uint8),
        ("expected_serve_side", ctypes.c_uint8),
        ("winner", ctypes.c_uint8),
        ("fault_triggered", ctypes.c_uint8),
        ("state_changed", ctypes.c_uint8),
        ("state_hash", ctypes.c_uint64),
    ]


def _default_lib_name() -> str:
    sys_name = platform.system()
    if sys_name == "Darwin":
        return "libagon.dylib"
    if sys_name == "Windows":
        return "agon.dll"
    return "libagon.so"


def find_libagon(explicit_path: str | None = None) -> Path:
    if explicit_path:
        return Path(explicit_path)
    env_path = os.environ.get("AGON_LIB_PATH")
    if env_path:
        return Path(env_path)
    lib_name = _default_lib_name()
    repo_root = Path(__file__).resolve().parents[2]
    candidates = [
        repo_root / "target" / "release" / lib_name,
        repo_root / "target" / "debug" / lib_name,
    ]
    cargo_target = os.environ.get("CARGO_TARGET_DIR")
    if cargo_target:
        candidates.insert(0, Path(cargo_target) / "release" / lib_name)
    for c in candidates:
        if c.exists():
            return c
    raise FileNotFoundError(
        f"Could not find {lib_name}. Build with `cargo build --release -p agon` or set AGON_LIB_PATH."
    )


class AgonLib:
    def __init__(self, lib_path: str | None = None) -> None:
        path = find_libagon(lib_path)
        self._lib = ctypes.CDLL(str(path))
        self._bind()

    def _bind(self) -> None:
        L = self._lib
        L.agon_world_new_with_hz.argtypes = [ctypes.c_uint8, ctypes.c_uint8, ctypes.c_uint64, ctypes.c_uint32]
        L.agon_world_new_with_hz.restype = ctypes.c_void_p
        L.agon_world_new_team.argtypes = [
            ctypes.c_uint8,
            ctypes.c_uint8,
            ctypes.c_uint64,
            ctypes.c_uint32,
            ctypes.c_uint8,
        ]
        L.agon_world_new_team.restype = ctypes.c_void_p
        L.agon_world_active_athletes.argtypes = [ctypes.c_void_p]
        L.agon_world_active_athletes.restype = ctypes.c_uint8
        L.agon_world_athlete_pos.argtypes = [ctypes.c_void_p, ctypes.c_uint8, ctypes.POINTER(ctypes.c_double)]
        L.agon_world_give_possession.argtypes = [ctypes.c_void_p, ctypes.c_uint8]
        L.agon_world_give_possession.restype = ctypes.c_uint8
        L.agon_world_ball_carrier.argtypes = [ctypes.c_void_p]
        L.agon_world_ball_carrier.restype = ctypes.c_uint8
        L.agon_world_set_athlete_pose.argtypes = [
            ctypes.c_void_p,
            ctypes.c_uint8,
            ctypes.c_double,
            ctypes.c_double,
            ctypes.c_double,
            ctypes.c_double,
        ]
        L.agon_world_set_athlete_pose.restype = ctypes.c_uint8
        L.agon_world_set_los_x.argtypes = [ctypes.c_void_p, ctypes.c_double]
        L.agon_world_soccer_offside_mask.argtypes = [ctypes.c_void_p, ctypes.c_uint8, ctypes.c_uint8]
        L.agon_world_soccer_offside_mask.restype = ctypes.c_uint32
        L.agon_world_last_team_telemetry.argtypes = [ctypes.c_void_p]
        L.agon_world_last_team_telemetry.restype = AgonTeamTelemetry
        L.agon_world_free.argtypes = [ctypes.c_void_p]
        L.agon_world_launch_ball.restype = ctypes.c_uint8
        L.agon_world_launch_ball.argtypes = [ctypes.c_void_p] + [ctypes.c_double] * 9
        L.agon_world_step.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
        L.agon_world_step.restype = AgonStepSummary
        L.agon_world_eval_continuous.argtypes = [
            ctypes.c_void_p,
            ctypes.c_double,
            ctypes.POINTER(ctypes.c_double),
            ctypes.POINTER(ctypes.c_double),
        ]
        L.agon_hardware_detect.argtypes = []
        L.agon_hardware_detect.restype = AgonHardwareProfile
        L.agon_recommended_sim_hz.argtypes = [AgonHardwareProfile, ctypes.c_uint32]
        L.agon_recommended_sim_hz.restype = ctypes.c_uint32

        L.agon_batch_new.argtypes = [ctypes.c_uint8, ctypes.c_uint8, ctypes.c_uint32, ctypes.c_uint64]
        L.agon_batch_new.restype = ctypes.c_void_p
        L.agon_batch_free.argtypes = [ctypes.c_void_p]
        L.agon_batch_launch_fan.restype = ctypes.c_uint8
        L.agon_batch_launch_fan.argtypes = [ctypes.c_void_p] + [ctypes.c_double] * 9
        L.agon_batch_step_auto.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
        L.agon_batch_step_auto.restype = ctypes.c_uint64

        L.agon_rule_tennis_new.argtypes = [ctypes.c_uint8, ctypes.c_uint8, ctypes.c_uint8]
        L.agon_rule_tennis_new.restype = ctypes.c_void_p
        L.agon_rule_tennis_free.argtypes = [ctypes.c_void_p]
        L.agon_rule_tennis_point.argtypes = [ctypes.c_void_p, ctypes.c_uint8]
        L.agon_rule_tennis_point.restype = AgonTennisState

        L.agon_rule_pickleball_new.argtypes = [ctypes.c_uint8] * 4
        L.agon_rule_pickleball_new.restype = ctypes.c_void_p
        L.agon_rule_pickleball_free.argtypes = [ctypes.c_void_p]
        L.agon_rule_pickleball_free.restype = None
        L.agon_rule_step_pickleball.argtypes = [ctypes.c_void_p, AgonPickleballEvent]
        L.agon_rule_step_pickleball.restype = AgonPickleballState

    def pickleball_rules(
        self, *, rally_scoring: bool = False, doubles: bool = True,
        best_of: int = 3, target_points: int = 11,
    ) -> AgonPickleballRules:
        return AgonPickleballRules(self._lib, rally_scoring, doubles, best_of, target_points)

    def hardware_detect(self) -> AgonHardwareProfile:
        return self._lib.agon_hardware_detect()

    def recommended_sim_hz(self, hw: AgonHardwareProfile, display_hz: int) -> int:
        return int(self._lib.agon_recommended_sim_hz(hw, display_hz))

    def world(
        self,
        sport: int = SPORT_TENNIS_ITF,
        surface: int = SURFACE_DEFAULT,
        seed: int = 1,
        sim_hz: int = 240,
        athletes_per_team: int = 1,
    ) -> "AgonWorld":
        return AgonWorld(self._lib, sport, surface, seed, sim_hz, athletes_per_team)

    def batch(self, sport: int = SPORT_TENNIS_ITF, count: int = 1024, surface: int = SURFACE_DEFAULT, seed: int = 1) -> "AgonBatch":
        return AgonBatch(self._lib, sport, surface, count, seed)

    def tennis_rules(self, best_of_sets: int = 3, tiebreak_target: int = 7, final_set_tiebreak: bool = True) -> "AgonTennisRules":
        return AgonTennisRules(self._lib, best_of_sets, tiebreak_target, final_set_tiebreak)


class AgonWorld:
    def __init__(
        self,
        lib: ctypes.CDLL,
        sport: int,
        surface: int,
        seed: int,
        sim_hz: int,
        athletes_per_team: int = 1,
    ) -> None:
        self._lib = lib
        if athletes_per_team == 1:
            self._ptr = lib.agon_world_new_with_hz(sport, surface, seed, sim_hz)
        else:
            self._ptr = lib.agon_world_new_team(sport, surface, seed, sim_hz, athletes_per_team)

    @property
    def active_athletes(self) -> int:
        return int(self._lib.agon_world_active_athletes(self._ptr))

    def athlete_pos(self, athlete_idx: int) -> Tuple[float, float, float]:
        p = (ctypes.c_double * 3)()
        self._lib.agon_world_athlete_pos(self._ptr, athlete_idx, p)
        return (p[0], p[1], p[2])

    def give_possession(self, athlete_idx: int) -> bool:
        return bool(self._lib.agon_world_give_possession(self._ptr, athlete_idx))

    @property
    def ball_carrier(self) -> int:
        return int(self._lib.agon_world_ball_carrier(self._ptr))

    def set_athlete_pose(self, athlete_idx: int, px: float, pz: float, vx: float = 0.0, vz: float = 0.0) -> bool:
        return bool(self._lib.agon_world_set_athlete_pose(self._ptr, athlete_idx, px, pz, vx, vz))

    def set_los_x(self, los_x: float) -> None:
        self._lib.agon_world_set_los_x(self._ptr, los_x)

    def soccer_offside_mask(self, attacking_team: int, passer_id: int) -> int:
        return int(self._lib.agon_world_soccer_offside_mask(self._ptr, attacking_team, passer_id))

    def last_team_telemetry(self) -> AgonTeamTelemetry:
        return self._lib.agon_world_last_team_telemetry(self._ptr)

    def launch(self, pos: Tuple[float, float, float], vel: Tuple[float, float, float], omega: Tuple[float, float, float]) -> None:
        if not self._lib.agon_world_launch_ball(self._ptr, *pos, *vel, *omega):
            raise ValueError("ball launch position is outside the arena")

    def step(self, steps: int = 1) -> AgonStepSummary:
        return self._lib.agon_world_step(self._ptr, steps)

    def eval_continuous(self, alpha: float) -> Tuple[Tuple[float, float, float], Tuple[float, float, float]]:
        p = (ctypes.c_double * 3)()
        v = (ctypes.c_double * 3)()
        self._lib.agon_world_eval_continuous(self._ptr, alpha, p, v)
        return (p[0], p[1], p[2]), (v[0], v[1], v[2])

    def close(self) -> None:
        if self._ptr:
            self._lib.agon_world_free(self._ptr)
            self._ptr = None

    def __enter__(self) -> "AgonWorld":
        return self

    def __exit__(self, *_args: object) -> None:
        self.close()


class AgonBatch:
    def __init__(self, lib: ctypes.CDLL, sport: int, surface: int, count: int, seed: int) -> None:
        self._lib = lib
        self._ptr = lib.agon_batch_new(sport, surface, count, seed)
        self.count = count

    def launch_fan(self, pos: Tuple[float, float, float], vel: Tuple[float, float, float], omega: Tuple[float, float, float]) -> None:
        if not self._lib.agon_batch_launch_fan(self._ptr, *pos, *vel, *omega):
            raise ValueError("a ball launch position is outside the arena")

    def step_auto(self, steps: int = 240) -> int:
        return int(self._lib.agon_batch_step_auto(self._ptr, steps))

    def close(self) -> None:
        if self._ptr:
            self._lib.agon_batch_free(self._ptr)
            self._ptr = None

    def __enter__(self) -> "AgonBatch":
        return self

    def __exit__(self, *_args: object) -> None:
        self.close()


class AgonTennisRules:
    def __init__(self, lib: ctypes.CDLL, best_of_sets: int, tiebreak_target: int, final_set_tiebreak: bool) -> None:
        self._lib = lib
        self._ptr = lib.agon_rule_tennis_new(best_of_sets, tiebreak_target, 1 if final_set_tiebreak else 0)

    def point_won(self, team: int) -> AgonTennisState:
        return self._lib.agon_rule_tennis_point(self._ptr, team)

    def close(self) -> None:
        if self._ptr:
            self._lib.agon_rule_tennis_free(self._ptr)
            self._ptr = None

    def __enter__(self) -> "AgonTennisRules":
        return self

    def __exit__(self, *_args: object) -> None:
        self.close()



class AgonPickleballRules:
    def __init__(
        self, lib: ctypes.CDLL, rally_scoring: bool, doubles: bool, best_of: int, target_points: int,
    ) -> None:
        self._lib = lib
        self._ptr = lib.agon_rule_pickleball_new(rally_scoring, doubles, best_of, target_points)

    def step(self, event: AgonPickleballEvent) -> AgonPickleballState:
        return self._lib.agon_rule_step_pickleball(self._ptr, event)

    def momentum_entry(self, player_id: int, team: int) -> AgonPickleballState:
        return self.step(AgonPickleballEvent(PICKLEBALL_NVZ_MOMENTUM_ENTRY, player_id, team))

    def momentum_reestablished(self, player_id: int) -> AgonPickleballState:
        return self.step(AgonPickleballEvent(PICKLEBALL_NVZ_MOMENTUM_REESTABLISHED, player_id))

    def close(self) -> None:
        if self._ptr:
            self._lib.agon_rule_pickleball_free(self._ptr)
            self._ptr = None

    def __enter__(self) -> AgonPickleballRules:
        return self

    def __exit__(self, *_args: object) -> None:
        self.close()
