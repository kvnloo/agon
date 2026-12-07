// Unity C# P/Invoke binding matching `crates/agon/include/agon.h`.
// Drop `libagon.dylib` / `libagon.so` / `agon.dll` / `libagon.a` (iOS __Internal) into Assets/Plugins/.

using System;
using System.Runtime.InteropServices;

namespace Agon
{
    [StructLayout(LayoutKind.Sequential)]
    public struct AgonHardwareProfile
    {
        public byte ArchId;
        public byte SimdTier;
        public byte Accelerator;
        public byte UnifiedMemory;
        public ushort LogicalCores;
        public ushort CacheLineBytes;
        public ushort PreferredSoaTile;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct AgonStepSummary
    {
        public ulong Tick;
        public ulong StateHash;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 3)] public double[] BallPos;
        [MarshalAs(UnmanagedType.ByValArray, SizeConst = 3)] public double[] BallVel;
        public byte CollisionKind;
        public byte BouncedGround;
        public byte BounceInBounds;
        public byte CrossedNet;
        public sbyte ScoredSide;
        public byte ShotPoints;
        public byte AthleteStruck;
        public byte SweetSpotStrike;
    }

    public static class AgonNative
    {
#if UNITY_IOS && !UNITY_EDITOR
        private const string LibName = "__Internal";
#else
        private const string LibName = "agon";
#endif
        [DllImport(LibName)] public static extern AgonHardwareProfile agon_hardware_detect();
        [DllImport(LibName)] public static extern uint agon_recommended_sim_hz(AgonHardwareProfile hw, uint displayHz);
        [DllImport(LibName)] public static extern IntPtr agon_world_new_with_hz(byte sportId, byte surfaceId, ulong seed, uint simHz);
        [DllImport(LibName)] public static extern void agon_world_free(IntPtr handle);
        [DllImport(LibName)] public static extern AgonStepSummary agon_world_step(IntPtr handle, uint steps);
        [DllImport(LibName)] public static extern void agon_world_eval_continuous(IntPtr handle, double alpha, [Out] double[] outPos, [Out] double[] outVel);
        [DllImport(LibName)] public static extern ulong agon_world_state_hash(IntPtr handle);
    }
}
