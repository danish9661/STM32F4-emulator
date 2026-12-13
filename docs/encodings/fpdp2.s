	@ Negative probes (2026-12-13, GAS 2.43, -mcpu=cortex-m7
	@ -mfpu=neon-vfpv4 -mfloat-abi=hard). Each line below was fed
	@ single-line to arm-none-eabi-as; all were REJECTED:
	@   vcvt.f64.f16 d0, s1
	@     -> Error: selected processor does not support fp16 instruction
	@   vcvt.f16.f64 s0, d1
	@     -> Error: selected processor does not support fp16 instruction
	@   vcvt.f32.f64 s0, s1   (wrong src class)
	@     -> Error: invalid instruction shape
	@ Conclusion: f16<->f64 encodings do not exist; the DP decoder
	@ faults selectors (2,*) and (3,*) with sz=1 (and (7,*) sz=0 is
	@ vcvt.f64.f32 only when opb3==6; other (7,*) forms fault).
	@ This file is comment-only so it assembles clean.
	.syntax unified
	.arch armv7-m
	.fpu neon-vfpv4
	.text
	.globl _start
_start:
	bx lr
