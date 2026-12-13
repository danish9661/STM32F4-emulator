	.syntax unified
	.arch armv7-m
	.fpu neon-vfpv4	@ fpv5-d32 equivalent encodings (d16+ need D32 profile)
	.text
	.globl _start
_start:
	@ 3-reg EE, sz=1 (D indices odd/high to pin extension bits)
	vadd.f64 d16, d17, d31
	vadd.f64 d0, d1, d2
	vsub.f64 d3, d4, d5
	vmul.f64 d6, d7, d8
	vdiv.f64 d9, d10, d11
	vmla.f64 d12, d13, d14
	vmls.f64 d15, d16, d17
	vnmul.f64 d18, d19, d20
	vnmla.f64 d21, d22, d23
	vnmls.f64 d24, d25, d26
	vfma.f64 d27, d28, d29
	vfms.f64 d30, d31, d0
	vfnma.f64 d1, d2, d3
	vfnms.f64 d4, d5, d6
	@ B-group DP
	vmov.f64 d16, d17
	vabs.f64 d18, d31
	vneg.f64 d19, d20
	vsqrt.f64 d21, d22
	vcmp.f64 d23, d24
	vcmpe.f64 d25, d26
	vcmp.f64 d27, #0.0
	vcmpe.f64 d28, #0.0
	@ vmov imm DP
	vmov.f64 d0, #1.0
	vmov.f64 d16, #1.0
	vmov.f64 d5, #-0.5
	vmov.f64 d31, #-0.5
	vmov.f64 d7, #2.0
	vmov.f64 d9, #6.75
	vmov.f64 d11, #0.5
	vmov.f64 d13, #-2.0
	@ vcvt int<->f64 (source/dest single S for int side?)
	vcvt.f64.s32 d16, s17
	vcvt.f64.u32 d16, s17
	vcvt.s32.f64 s18, d17
	vcvt.u32.f64 s18, d17
	@ vcvt f32<->f64
	vcvt.f64.f32 d16, s17
	vcvt.f32.f64 s18, d17
	@ fixed <-> f64 (Sd==Sm rule?)
	vcvt.f64.s32 d4, d4, #16
	vcvt.f64.u32 d5, d5, #16
	vcvt.s32.f64 d6, d6, #16
	vcvt.u32.f64 d7, d7, #16
	vcvt.f64.s32 d8, d8, #1
	vcvt.s32.f64 d9, d9, #31
	@ core <-> D
	vmov r0, r1, d16
	vmov d17, r2, r3
	vmov r4, r5, d31
	@ memory single + lists
	vldr.f64 d16, [r0]
	vstr.f64 d17, [r1, #8]
	vldm r0, {d16-d31}
	vstm r1, {d0-d15}
	vpush {d16-d19}
	vpop {d20-d23}
	vldmia r0, {d8-d9}
	vstmdb r1!, {d24-d25}
