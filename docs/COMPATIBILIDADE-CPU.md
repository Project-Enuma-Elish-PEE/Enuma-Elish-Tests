# Compatibilidade CPU-only do EET

Pedido de Mateus em 2026-12-30: cobrir do Asus EeePC 701 ao
ThinkPad linha P mais recente, com SPARC-V e UltraSPARC tambem.
Enki nao foi tocado nesta frente.

## O que existe

`cpu/` e um binario separado, `eet-cpu`, sem dependencias, sem
wgpu, sem winit, sem Fortran e sem GPU. Ele le o `TMNKWRLD` do
Enki por amostragem com seek, desenha terreno, agua, cidade OBJ
limitada e vegetacao por hash em software, com z-buffer proprio,
e grava PNG ou PPM. `jogar` usa terminal ANSI com WASD, R, F e Q.
Qualidade adapta pela escala interna quando o quadro passa do
alvo do perfil.

Separado de proposito: o binario principal continua com o
Renderer da Haruna e a Ishtar completa. CPU-only nao finge ser o
mesmo caminho, e o caminho GPU nao paga custo por ele.

## Perfis

| Perfil | Quadro | Grade amostrada | Vista | Triangulos cidade | Teto declarado |
| --- | ---: | ---: | ---: | ---: | ---: |
| eeepc701 | 400x240 | 128 | 900 m | 12000 | 64 MiB |
| sparc-v8 | 320x240 | 128 | 800 m | 8000 | 64 MiB |
| ultrasparc | 512x320 | 192 | 1400 m | 30000 | 128 MiB |
| equilibrado | 800x450 | 256 | 2200 m | 80000 | 256 MiB |
| thinkpad-p | 1280x720 | 512 | 4500 m | 300000 | 1024 MiB |

Automatico: SPARC vira sparc-v8, SPARC64 vira ultrasparc, x86 de
32 bits ou ate 768 MiB de RAM vira eeepc701, ate 2 GiB vira
ultrasparc, 8 nucleos ou mais com 8 GiB ou mais vira thinkpad-p,
o resto equilibrado. Forcar com `--perfil`.

Mundo de grade 8100 nunca entra inteiro: a amostragem le so a
grade do perfil por seek. Campos `water`, `temp` e `humid` nao
entram no CPU-only. Agua nasce de altura, rio e nivel do mar,
sem usar o gabarito `water`.

## Arquiteturas e limites honestos

- EeePC 701: Celeron M x86 de 32 bits, 512 MiB, tela 800x480.
  Alvo Rust `i686-unknown-linux-gnu`, baseline Pentium M,
  que e o degrau do Celeron M do 701, com SSE2 e sem AVX. Java 17 nao e requisito do
  CPU-only, porque a maquina nao aguenta a interface completa
  com folga. Terminal ou PNG.
- ThinkPad linha P recente: perfil thinkpad-p em CPU, ou o EET
  principal com GPU quando houver. CPU-only aqui e reserva e
  referencia de desempenho, nao substituto do Renderer dela.
- ARM64 e RISC-V 64: alvos Rust padrao, mesmo codigo sem
  dependencia. Sem teste em hardware nesta VM.
- SPARC64 Linux: alvo Rust `sparc64-unknown-linux-gnu`.
  Big-endian tratado com leitura little-endian explicita do
  arquivo, sem reinterpretar memoria.
- UltraSPARC Solaris: Rust `sparcv9-sun-solaris` existe como
  alvo, mas toolchain e std variam por instalacao. Reserva C99
  `cpu/eet_cpu.c` compila com `cc` do sistema e le o mesmo
  formato com os mesmos perfis, saida PPM.
- SPARC V8: Rust nao oferece alvo std utilizavel para esse
  degrau. Cobertura e a reserva C99, declarada como tal, sem
  fingir binario Rust.

Build generico, nunca `-march=native` em binario para outra
maquina:

```sh
./cpu/build-cpu.sh
./cpu/build-cpu.sh i686-unknown-linux-gnu
./cpu/build-cpu.sh sparc64-unknown-linux-gnu
./run.sh cpu --bin mundo.bin --perfil eeepc701
./run.sh cpu-shot --bin mundo.bin --perfil ultrasparc --out cpu.png
```

## Verificacao feita

Smoke dos cinco perfis, testes unitarios de perfil, endian e
render, foto da fixture, foto de mundo real amostrado e reserva
C99 compilada e executada sobre o mesmo mundo. Check cruzado passou para i686 Pentium M, ARM64,
RISC-V 64 e SPARC64 nesta VM. Link cruzado final pede linker do
alvo instalado, que esta VM nao tem para essas arquiteturas. Hardware
real EeePC, SPARC e ThinkPad P seguem prova na maquina.
