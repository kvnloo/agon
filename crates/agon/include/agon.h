#ifndef AGON_H
#define AGON_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Roster capacity (supports 1v1, 2v2, 5v5 Basketball, 11v11 Soccer & NFL Football) */
#define AGON_MAX_ATHLETES              22

/* Sport IDs */
#define AGON_SPORT_TENNIS_ITF          0
#define AGON_SPORT_PICKLEBALL_2026     1
#define AGON_SPORT_SOCCER_FIFA         2
#define AGON_SPORT_FOOTBALL_NFL        3
#define AGON_SPORT_BASKETBALL_NBA_FIBA 4
#define AGON_SPORT_PADEL_FIP           5
#define AGON_SPORT_TABLE_TENNIS_ITTF   6
#define AGON_SPORT_VOLLEYBALL_FIVB     7
#define AGON_SPORT_BADMINTON_BWF       8
#define AGON_SPORT_BASEBALL_MLB        9
#define AGON_SPORT_GOLF_USGA           10

/* Surface IDs (pass 255 for sport default) */
#define AGON_SURFACE_DEFAULT           255
#define AGON_SURFACE_TENNIS_HARD       0
#define AGON_SURFACE_TENNIS_CLAY       1
#define AGON_SURFACE_TENNIS_GRASS      2
#define AGON_SURFACE_PICKLEBALL_OUT    3
#define AGON_SURFACE_PICKLEBALL_IN     4
#define AGON_SURFACE_SOCCER_TURF       5
#define AGON_SURFACE_SOCCER_WET_TURF   6
#define AGON_SURFACE_FOOTBALL_TURF     7
#define AGON_SURFACE_BASKETBALL_WOOD   8
#define AGON_SURFACE_PADEL_TURF        9
#define AGON_SURFACE_TABLE_TENNIS_WOOD 10
#define AGON_SURFACE_VOLLEYBALL_WOOD   11
#define AGON_SURFACE_BADMINTON_SYNTH   12
#define AGON_SURFACE_BASEBALL_TURF     13
#define AGON_SURFACE_GOLF_FAIRWAY      14
#define AGON_SURFACE_RIGID_PLATE       15

/* Collision Kinds */
#define AGON_COLLISION_NONE            0
#define AGON_COLLISION_GROUND          1
#define AGON_COLLISION_NET_MESH        2
#define AGON_COLLISION_NET_CORD        3
#define AGON_COLLISION_NET_POST        4
#define AGON_COLLISION_BACKBOARD       5
#define AGON_COLLISION_RIM             6
#define AGON_COLLISION_GOAL_POST       7
#define AGON_COLLISION_CROSSBAR        8
#define AGON_COLLISION_WALL_GLASS      9
#define AGON_COLLISION_WALL_MESH       10

/* Rule Phases */
#define AGON_PHASE_IDLE                0
#define AGON_PHASE_LIVE                1
#define AGON_PHASE_TERMINAL            2

typedef struct AgonWorldHandle AgonWorldHandle;
typedef struct AgonBatchHandle AgonBatchHandle;
typedef struct AgonPickleballRuleHandle AgonPickleballRuleHandle;
typedef struct AgonTennisRuleHandle AgonTennisRuleHandle;
typedef struct AgonRollbackHandle AgonRollbackHandle;

typedef struct AgonAthleteInputFfi {
    double move_x;
    double move_z;
    double aim_x;
    double aim_z;
    uint8_t shot_type;
    uint8_t charge_held;
    uint8_t strike_pressed;
    uint8_t dive_pressed;
} AgonAthleteInputFfi;

typedef struct AgonStepSummary {
    uint64_t tick;
    uint64_t state_hash;
    double ball_pos[3];
    double ball_vel[3];
    uint8_t collision_kind;
    uint8_t bounced_ground;
    uint8_t bounce_in_bounds;
    uint8_t crossed_net;
    int8_t scored_side;
    uint8_t shot_points;
    uint8_t athlete_struck;
    uint8_t sweet_spot_strike;
} AgonStepSummary;

typedef struct AgonTeamTelemetryFfi {
    uint8_t ball_carrier_id;
    uint8_t athlete_contacts;
    uint8_t pass_released_by;
    uint8_t pass_receiver_id;
    uint8_t pass_completed;
    uint8_t pass_intercepted;
    uint8_t pass_incomplete;
    uint8_t offside_detected;
    uint8_t offside_athlete_id;
    uint8_t offside_team;
    uint8_t tackle_contact;
    uint8_t tackler_id;
    uint8_t tackled_id;
    uint8_t rebound_athlete_id;
    uint8_t rebound_offensive;
    uint8_t rebound_defensive;
    uint8_t screen_contact;
    uint8_t screen_legal;
    uint8_t screener_id;
    uint8_t screened_id;
    uint8_t _reserved[4];
    double tackle_spot_x;
    double offside_line_team0_x;
    double offside_line_team1_x;
} AgonTeamTelemetryFfi;

/* Momentum entry uses player_id and team. Reestablishment uses player_id. */
enum AgonPickleballEventKind {
    AGON_PICKLEBALL_NVZ_MOMENTUM_ENTRY = 11,
    AGON_PICKLEBALL_NVZ_MOMENTUM_REESTABLISHED = 12
};

typedef struct AgonPickleballEventFfi {
    uint8_t kind;
    uint8_t player_id;
    uint8_t team;
    uint8_t side;
    uint8_t in_nvz;
    uint8_t in_bounds;
    uint8_t fault_reason;
    uint8_t _reserved;
    double pos_x;
    double pos_z;
} AgonPickleballEventFfi;

typedef struct AgonPickleballStateFfi {
    uint8_t phase;
    uint8_t score_0;
    uint8_t score_1;
    uint8_t games_0;
    uint8_t games_1;
    uint8_t serving_team;
    uint8_t server_number;
    uint8_t active_server;
    uint8_t expected_serve_side;
    uint8_t winner;
    uint8_t fault_triggered;
    uint8_t state_changed;
    uint64_t state_hash;
} AgonPickleballStateFfi;

/* Physics WorldKernel C-ABI */
AgonWorldHandle* agon_world_new(uint8_t sport_id, uint8_t surface_id, uint64_t seed);
AgonWorldHandle* agon_world_new_with_hz(uint8_t sport_id, uint8_t surface_id, uint64_t seed, uint32_t sim_hz);
AgonWorldHandle* agon_world_new_team(
    uint8_t sport_id,
    uint8_t surface_id,
    uint64_t seed,
    uint32_t sim_hz,
    uint8_t athletes_per_team
);
uint8_t agon_world_active_athletes(const AgonWorldHandle* handle);
void agon_world_athlete_pos(const AgonWorldHandle* handle, uint8_t athlete_idx, double* out_xyz);
void agon_world_free(AgonWorldHandle* handle);
void agon_world_reset(AgonWorldHandle* handle, uint8_t sport_id, uint8_t surface_id, uint64_t seed);
AgonStepSummary agon_world_step(AgonWorldHandle* handle, uint32_t steps);
AgonStepSummary agon_world_step_with_input(
    AgonWorldHandle* handle,
    uint8_t athlete_idx,
    AgonAthleteInputFfi input,
    uint32_t steps
);
AgonStepSummary agon_world_step_all_inputs(
    AgonWorldHandle* handle,
    const AgonAthleteInputFfi* inputs_ptr,
    uint8_t input_count,
    uint32_t steps
);
uint8_t agon_world_give_possession(AgonWorldHandle* handle, uint8_t athlete_idx);
uint8_t agon_world_ball_carrier(const AgonWorldHandle* handle);
uint8_t agon_world_set_athlete_pose(
    AgonWorldHandle* handle,
    uint8_t athlete_idx,
    double px,
    double pz,
    double vx,
    double vz
);
void agon_world_set_los_x(AgonWorldHandle* handle, double los_x);
uint32_t agon_world_soccer_offside_mask(
    const AgonWorldHandle* handle,
    uint8_t attacking_team,
    uint8_t passer_id
);
AgonTeamTelemetryFfi agon_world_last_team_telemetry(const AgonWorldHandle* handle);
/* Returns 1 on success, 0 for a null world or an invalid arena position. */
uint8_t agon_world_launch_ball(
    AgonWorldHandle* handle,
    double px, double py, double pz,
    double vx, double vy, double vz,
    double wx, double wy, double wz
);
void agon_world_eval_continuous(
    const AgonWorldHandle* handle,
    double alpha,
    double* out_pos_xyz,
    double* out_vel_xyz
);
void agon_world_ball_pos(const AgonWorldHandle* handle, double* out_xyz);
void agon_world_ball_vel(const AgonWorldHandle* handle, double* out_xyz);
void agon_world_ball_omega(const AgonWorldHandle* handle, double* out_xyz);
uint64_t agon_world_state_hash(const AgonWorldHandle* handle);

/* Pickleball USAPA 2026 RuleKernel C-ABI */
AgonPickleballRuleHandle* agon_rule_pickleball_new(
    uint8_t rally_scoring,
    uint8_t doubles,
    uint8_t best_of,
    uint8_t target_points
);
void agon_rule_pickleball_free(AgonPickleballRuleHandle* handle);
AgonPickleballStateFfi agon_rule_step_pickleball(
    AgonPickleballRuleHandle* handle,
    AgonPickleballEventFfi event
);

/* Hardware Fingerprint & Deterministic Route Selection */
#define AGON_SIMD_SCALAR               0
#define AGON_SIMD_WASM_SIMD128         1
#define AGON_SIMD_ARM_NEON             2
#define AGON_SIMD_ARM_NEON_DOTPROD     3
#define AGON_SIMD_X86_AVX2_FMA         4
#define AGON_SIMD_X86_AVX512           5

#define AGON_ROUTE_SCALAR_Q32          0
#define AGON_ROUTE_CPU_SOA_SIMD        1
#define AGON_ROUTE_CPU_PARALLEL_SOA    2
#define AGON_ROUTE_GPU_COMPUTE_BATCH   3

typedef struct AgonHardwareProfile {
    uint8_t arch_id;
    uint8_t simd_tier;
    uint8_t accelerator;
    uint8_t unified_memory;
    uint16_t logical_cores;
    uint16_t cache_line_bytes;
    uint16_t preferred_soa_tile;
} AgonHardwareProfile;

typedef struct AgonWorkloadRequest {
    uint32_t world_count;
    uint32_t steps_per_call;
    uint8_t require_bit_exact_rollback;
    uint32_t frame_budget_us;
} AgonWorkloadRequest;

typedef struct AgonExecutionPlan {
    uint8_t route;
    uint16_t worker_threads;
    uint16_t tile_worlds;
    uint8_t bit_exact_guaranteed;
} AgonExecutionPlan;

typedef struct AgonTennisStateFfi {
    uint8_t phase;
    uint8_t points_0;
    uint8_t points_1;
    uint8_t games_0;
    uint8_t games_1;
    uint8_t sets_0;
    uint8_t sets_1;
    uint8_t in_tiebreak;
    uint8_t server_team;
    uint8_t winner;
    uint8_t state_changed;
    uint64_t state_hash;
} AgonTennisStateFfi;

AgonHardwareProfile agon_hardware_detect(void);
AgonExecutionPlan agon_select_route(AgonHardwareProfile hw, AgonWorkloadRequest req);
uint32_t agon_recommended_sim_hz(AgonHardwareProfile hw, uint32_t target_display_hz);
uint32_t agon_negotiate_match_sim_hz(
    AgonHardwareProfile hw_a, uint32_t display_a_hz,
    AgonHardwareProfile hw_b, uint32_t display_b_hz
);

/* Multi-World Parallel SoA Batch C-ABI */
AgonBatchHandle* agon_batch_new(uint8_t sport_id, uint8_t surface_id, uint32_t world_count, uint64_t base_seed);
void agon_batch_free(AgonBatchHandle* handle);
/* Returns 1 on success, 0 for a null batch or an invalid lane position. */
uint8_t agon_batch_launch_fan(
    AgonBatchHandle* handle,
    double px, double py, double pz,
    double vx, double vy, double vz,
    double wx, double wy, double wz
);
uint64_t agon_batch_step_auto(AgonBatchHandle* handle, uint32_t steps);
uint64_t agon_batch_state_hash(const AgonBatchHandle* handle);

/* Tennis ITF RuleKernel C-ABI */
AgonTennisRuleHandle* agon_rule_tennis_new(uint8_t best_of_sets, uint8_t tiebreak_target, uint8_t final_set_tiebreak);
void agon_rule_tennis_free(AgonTennisRuleHandle* handle);
AgonTennisStateFfi agon_rule_tennis_point(AgonTennisRuleHandle* handle, uint8_t team);

/* Deterministic GGPO Rollback RingBuffer C-ABI */
typedef struct AgonRollbackStats {
    uint64_t current_frame;
    uint64_t confirmed_frame;
    uint64_t total_ticks_advanced;
    uint64_t total_rollbacks;
    uint64_t total_resimulated_ticks;
    uint32_t max_rollback_depth;
    uint64_t predictions_matched;
    uint64_t mispredictions;
    uint64_t stale_packets_ignored;
    uint64_t window_overflows;
} AgonRollbackStats;

AgonRollbackHandle* agon_rollback_new(
    uint8_t sport_id,
    uint8_t surface_id,
    uint64_t seed,
    uint32_t sim_hz,
    uint8_t athletes_per_team,
    uint32_t local_mask
);
void agon_rollback_free(AgonRollbackHandle* handle);
AgonStepSummary agon_rollback_advance_local(
    AgonRollbackHandle* handle,
    uint8_t local_athlete_idx,
    AgonAthleteInputFfi input
);
uint8_t agon_rollback_receive_remote(
    AgonRollbackHandle* handle,
    uint64_t frame,
    uint8_t athlete_idx,
    AgonAthleteInputFfi input
);
AgonRollbackStats agon_rollback_stats(const AgonRollbackHandle* handle);
uint64_t agon_rollback_confirmed_hash(const AgonRollbackHandle* handle, uint64_t* out_frame);

#ifdef __cplusplus
}
#endif

#endif /* AGON_H */
