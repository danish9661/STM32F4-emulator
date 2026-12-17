# betaflight_f405.bin — provenance

Betaflight **2026.12.2** unified firmware for STM32F405
(`betaflight_2026.12.2_STM32F405.hex`, sha256
`efb1bcc4a7de83286a9dd24f02a60c515dd77ed8df0aea87053820dee97a1079`),
converted Intel HEX → raw flash bin at 0x08000000 with the repo's
`parseIntelHex` (site/loaders.js), trimmed to the last non-zero byte
(681,102 bytes; hex span 0x08000000–0x080A6491, one zero-filled gap at
0x08000188–0x08008000). The untrimmed 1 MiB image is byte-identical to
the one booted CLI-PASS on the own stm32f405 map in AGENTS §231
(.pw-scratch/fwhunt4/probe_bf_f405_cli2.mjs).

Board: stm32f405rg record (site/boards.js) — flash 1 MiB, RAM 128 KiB
@0x20000000 + CCM 64 KiB @0x10000000 (the guest SP 0x1000FFF0 lives in
CCM), SVD stm32f405.svd.

CLI transport (census 2026-12-16): **USB-CDC only**. Enumeration
(VID 0483:PID 5740, "Betaflight (STM32F405)", 67-byte CDC config) →
send `#` on EP1 OUT → `Entering CLI Mode…` banner + commands on EP1 IN.
No UART port emits anything in the first ~120M instructions and `#`/
`version\r` injected on USART1/2/3/6 + UART4/5 produced no output
(.pw-scratch/flightdemo/probe_uart.mjs). The webui usbhost script
(kind `betaflight` in site/usbhost.js) plays the §231 enumeration,
forwards EP1 IN text into the Serial area, auto-sends `#` after
enumeration, and routes the Serial input box (Port: auto/USB CDC) to
EP1 OUT.
