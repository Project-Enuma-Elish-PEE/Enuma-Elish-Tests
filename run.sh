#!/bin/sh
# Enuma Elish Tests (EET): comando unico para rodar.
#
#   ./run.sh                      compila e abre a interface do EET
#   ./run.sh mundo.bin            abre a interface ja com esse mundo
#   ./run.sh mundo.bin --marduk cidade.obj
#                                 idem, com a cidade do Marduk no campo
#                                 dela (--cidade e sinonimo, aceita
#                                 pasta, cidade.obj, cidade-lod1.obj,
#                                 cidade.bin e manifesto.json)
#   ./run.sh --cache pasta        abre listando os .bin dessa pasta
#   ./run.sh smoke                compila e roda o smoke headless
#   ./run.sh cpu --bin mundo.bin  joga CPU-only no terminal, sem GPU
#   ./run.sh cpu-shot --bin mundo.bin --out cpu.png
#                                 foto CPU-only, perfil automatico
#
# Detecta Rust, Java 17 ou maior e gfortran com OpenMP. Se faltar
# gfortran, baixa uma toolchain portatil para a pasta do usuario, sem
# sudo e sem tocar no sistema, e reusa nas proximas vezes. A mesma
# toolchain serve para a Ishtar. Para mudar o lugar, aponte
# ENUMA_TOOLCHAIN para outra pasta.
set -eu

RAIZ=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
cd "$RAIZ"

MODO="interface"
if [ "${1:-}" = "smoke" ]; then
    MODO="smoke"
    shift
fi
# CPU-only nao pede Java, gfortran nem GPU: binario separado em
# cpu/, do EeePC 701 ao ThinkPad P, SPARC pela reserva C99.
if [ "${1:-}" = "cpu" ] || [ "${1:-}" = "cpu-shot" ] || [ "${1:-}" = "cpu-smoke" ]; then
    COMANDO_CPU=jogar
    [ "$1" = "cpu-shot" ] && COMANDO_CPU=shot
    [ "$1" = "cpu-smoke" ] && COMANDO_CPU=smoke
    shift
    if ! command -v cargo >/dev/null 2>&1 && [ -x "$HOME/.cargo/bin/cargo" ]; then
        PATH="$HOME/.cargo/bin:$PATH"; export PATH
    fi
    if command -v cargo >/dev/null 2>&1; then
        RUSTFLAGS="${RUSTFLAGS:-} -C target-cpu=generic" cargo build --release --manifest-path cpu/Cargo.toml
        exec cpu/target/release/eet-cpu "$COMANDO_CPU" "$@"
    fi
    echo "cargo nao encontrado, usando reserva C99" >&2
    cc -O2 -std=c99 -o cpu/eet-cpu-c cpu/eet_cpu.c -lm
    exec cpu/eet-cpu-c "$COMANDO_CPU" "$@"
fi

erro() {
    echo "erro: $*" >&2
    exit 1
}

# Rust: PATH ou instalacao padrao do rustup.
if ! command -v cargo >/dev/null 2>&1 && [ -x "$HOME/.cargo/bin/cargo" ]; then
    PATH="$HOME/.cargo/bin:$PATH"
    export PATH
fi
command -v cargo >/dev/null 2>&1 || erro "cargo nao encontrado. Instale o Rust com rustup: https://rustup.rs"

# Java 17 ou maior, so para a interface. O smoke nao precisa.
java_ok() {
    JAVA_BIN=""
    JAVAC_BIN=""
    if [ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/java" ] && [ -x "$JAVA_HOME/bin/javac" ]; then
        JAVA_BIN="$JAVA_HOME/bin/java"
        JAVAC_BIN="$JAVA_HOME/bin/javac"
    elif command -v java >/dev/null 2>&1 && command -v javac >/dev/null 2>&1; then
        JAVA_BIN=java
        JAVAC_BIN=javac
    else
        return 1
    fi
    versao=$("$JAVA_BIN" -version 2>&1 | head -n 1 | sed -E 's/.*version "([0-9]+).*/\1/')
    case "$versao" in
        ''|*[!0-9]*) return 1 ;;
    esac
    [ "$versao" -ge 17 ]
}
if [ "$MODO" != "smoke" ] && ! java_ok; then
    erro "Java 17 ou maior nao encontrado (java e javac). Instale um JDK 17+ ou aponte JAVA_HOME. Para testar sem janela: ./run.sh smoke"
fi

# gfortran com OpenMP de verdade: compila e roda um programa minimo.
gfortran_ok() {
    [ -n "$1" ] && [ -x "$1" ] || return 1
    # carimbo: mesmo binario ja testado nao recompila o teste
    carimbo="${XDG_CACHE_HOME:-$HOME/.cache}/enuma-elish/gfortran-ok"
    if [ -f "$carimbo" ] && [ "$(cat "$carimbo" 2>/dev/null)" = "$1" ]; then
        return 0
    fi
    tmp=$(mktemp -d)
    printf 'program t\n  use omp_lib\n  print *, omp_get_max_threads()\nend program t\n' > "$tmp/t.f90"
    if "$1" -fopenmp "$tmp/t.f90" -o "$tmp/t" >/dev/null 2>&1 && "$tmp/t" >/dev/null 2>&1; then
        rm -rf "$tmp"
        mkdir -p "$(dirname "$carimbo")" && printf '%s' "$1" > "$carimbo"
        return 0
    fi
    rm -rf "$tmp"
    return 1
}

TOOLCHAIN="${ENUMA_TOOLCHAIN:-${XDG_CACHE_HOME:-$HOME/.cache}/enuma-elish/toolchain}"
GFORTRAN_BIN=""

if [ -n "${GFORTRAN:-}" ] && gfortran_ok "$GFORTRAN"; then
    GFORTRAN_BIN="$GFORTRAN"
elif command -v gfortran >/dev/null 2>&1 && gfortran_ok "$(command -v gfortran)"; then
    GFORTRAN_BIN=$(command -v gfortran)
elif gfortran_ok "$TOOLCHAIN/env/bin/gfortran"; then
    echo "gfortran portatil reaproveitado de $TOOLCHAIN/env"
    GFORTRAN_BIN="$TOOLCHAIN/env/bin/gfortran"
else
    case "$(uname -s)-$(uname -m)" in
        Linux-x86_64)  PLAT=linux-64 ;;
        Linux-aarch64) PLAT=linux-aarch64 ;;
        Darwin-x86_64) PLAT=osx-64 ;;
        Darwin-arm64)  PLAT=osx-arm64 ;;
        *) erro "sistema sem toolchain portatil automatica ($(uname -s) $(uname -m)). Instale gfortran com OpenMP e rode de novo, ou use WSL no Windows." ;;
    esac
    echo "gfortran nao encontrado. Baixando toolchain portatil, sem sudo:"
    echo "  micromamba de https://micro.mamba.pm/api/micromamba/$PLAT/latest"
    echo "  gfortran do conda-forge, para $TOOLCHAIN"
    echo "  e um download grande, cerca de 200 MB no linux-64, uma vez so."
    mkdir -p "$TOOLCHAIN"
    if command -v curl >/dev/null 2>&1; then
        curl -Ls "https://micro.mamba.pm/api/micromamba/$PLAT/latest" | tar -xj -C "$TOOLCHAIN" bin/micromamba
    elif command -v wget >/dev/null 2>&1; then
        wget -qO- "https://micro.mamba.pm/api/micromamba/$PLAT/latest" | tar -xj -C "$TOOLCHAIN" bin/micromamba
    else
        erro "preciso de curl ou wget para baixar a toolchain portatil."
    fi
    MAMBA_ROOT_PREFIX="$TOOLCHAIN/mamba-root" "$TOOLCHAIN/bin/micromamba" create -y \
        -p "$TOOLCHAIN/env" -c conda-forge gfortran
    gfortran_ok "$TOOLCHAIN/env/bin/gfortran" || erro "gfortran portatil baixou mas nao passou no teste de OpenMP."
    GFORTRAN_BIN="$TOOLCHAIN/env/bin/gfortran"
fi

# Se o gfortran e o portatil, o linker e o runtime precisam achar as
# bibliotecas dele, libgfortran e libgomp. Vale tambem para o build
# da Ishtar, que entra como dependencia do EET.
case "$GFORTRAN_BIN" in
    "$TOOLCHAIN"/*)
        LIBS="$TOOLCHAIN/env/lib"
        LIBRARY_PATH="$LIBS${LIBRARY_PATH:+:$LIBRARY_PATH}"
        export LIBRARY_PATH
        case "$(uname -s)" in
            Darwin)
                DYLD_LIBRARY_PATH="$LIBS${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}"
                export DYLD_LIBRARY_PATH
                ;;
            *)
                LD_LIBRARY_PATH="$LIBS${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
                export LD_LIBRARY_PATH
                ;;
        esac
        if ! command -v ar >/dev/null 2>&1; then
            for candidato in "$TOOLCHAIN"/env/bin/*-ar; do
                if [ -x "$candidato" ]; then
                    AR="$candidato"
                    export AR
                    break
                fi
            done
        fi
        ;;
esac

# O 3D e o app do Enki como biblioteca, dependencia de caminho ao lado
# igual o Temenanki faz. O repo dela e sha256 e o cargo nao clona
# sha256, entao quem clona e o git, aqui, uma vez so.
if [ ! -f ../Enki-Open-WorldGenerator/Cargo.toml ]; then
    echo "Enki nao encontrado ao lado. Clonando para ../Enki-Open-WorldGenerator"
    git clone https://github.com/Project-Enuma-Elish-PEE/Enki-Open-WorldGenerator ../Enki-Open-WorldGenerator
fi

# A Ishtar tambem e dependencia de caminho ao lado (patch no Cargo.toml),
# para o EET usar o mesmo codigo dela que estiver clonado aqui.
if [ ! -f ../Ishtar-Open-Shaders-Processor/Cargo.toml ]; then
    echo "Ishtar nao encontrada ao lado. Clonando para ../Ishtar-Open-Shaders-Processor"
    git clone https://github.com/Project-Enuma-Elish-PEE/Ishtar-Open-Shaders-Processor ../Ishtar-Open-Shaders-Processor
fi

echo "compilando o EET em release com $GFORTRAN_BIN"
# janela abre sem pagar build a cada vez: so compila se o binario
# faltar ou alguma fonte for mais nova que ele
if [ ! -x target/release/eet ] || [ -n "$(find src Cargo.toml Cargo.lock ../Ishtar-Open-Shaders-Processor/src ../Ishtar-Open-Shaders-Processor/fortran ../Ishtar-Open-Shaders-Processor/Cargo.toml -newer target/release/eet -print -quit 2>/dev/null)" ]; then
    GFORTRAN="$GFORTRAN_BIN" cargo build --release
else
    echo "binario atual, pulando cargo build"
fi

if [ "$MODO" = "smoke" ]; then
    exec ./target/release/eet smoke
fi

mkdir -p java/out
if [ ! -f java/out/Eet.class ] || [ java/Eet.java -nt java/out/Eet.class ]; then
    "$JAVAC_BIN" -d java/out java/Eet.java
fi

# Sem argumento e com o Enki clonado do lado, ja lista o cache dele.
if [ "$#" -eq 0 ] && [ -d ../Enki-Open-WorldGenerator/cache ]; then
    set -- --cache ../Enki-Open-WorldGenerator/cache
fi

exec "$JAVA_BIN" -cp java/out Eet "$RAIZ/target/release/eet" "$@"
