#!/bin/sh
# Build CPU-only generico: nunca -march=native, nunca AVX forcado.
# Uso: ./cpu/build-cpu.sh [alvo-rust]
# Alvos uteis: i686-unknown-linux-gnu, x86_64-unknown-linux-gnu,
# aarch64-unknown-linux-gnu, riscv64gc-unknown-linux-gnu,
# sparc64-unknown-linux-gnu, sparcv9-sun-solaris.
set -eu
RAIZ=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$RAIZ/cpu"
if ! command -v cargo >/dev/null 2>&1 && [ -x "$HOME/.cargo/bin/cargo" ]; then
    PATH="$HOME/.cargo/bin:$PATH"; export PATH
fi
# Baseline por arquitetura, sem instrucao que o alvo minimo nao tem.
if [ $# -ge 1 ]; then
    case "$1" in
        i686-*) CPU_ALVO=pentium-m ;;
        *) CPU_ALVO=generic ;;
    esac
    RUSTFLAGS="${RUSTFLAGS:-} -C target-cpu=$CPU_ALVO"
    export RUSTFLAGS
    echo "build cpu-only para $1 com target-cpu=$CPU_ALVO"
    cargo build --release --target "$1"
    echo "binario: cpu/target/$1/release/eet-cpu"
else
    RUSTFLAGS="${RUSTFLAGS:-} -C target-cpu=generic"
    export RUSTFLAGS
    echo "build cpu-only nativo generico, sem march native"
    cargo build --release
    echo "binario: cpu/target/release/eet-cpu"
fi
# Reserva C99 sempre que houver cc: e o caminho SPARC V8 e Solaris.
if command -v cc >/dev/null 2>&1; then
    cc -O2 -std=c99 -Wall -Wextra -o eet-cpu-c eet_cpu.c -lm
    echo "reserva C99: cpu/eet-cpu-c"
else
    echo "cc nao encontrado: reserva C99 nao compilada aqui"
fi
