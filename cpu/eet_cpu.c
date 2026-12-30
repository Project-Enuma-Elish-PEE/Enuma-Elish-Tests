/* EET CPU-only reserva C99: SPARC V8, UltraSPARC Solaris e
 * qualquer Unix sem Rust. Le TMNKWRLD little-endian explicito,
 * amostra por fseek, desenha voxel-space em PPM. Sem GPU, sem
 * biblioteca alem da libc e libm. Compilar:
 * cc -O2 -std=c99 -o eet-cpu-c eet_cpu.c -lm
 * Nao usar -march=native em binario para distribuir. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <stdint.h>

typedef struct { const char *nome; int largura, altura, grade; float vista, passo; } Perfil;
static const Perfil PERFIS[] = {
    {"eeepc701", 400, 240, 128, 900.0f, 7.0f},
    {"sparc-v8", 320, 240, 128, 800.0f, 8.0f},
    {"ultrasparc", 512, 320, 192, 1400.0f, 6.0f},
    {"equilibrado", 800, 450, 256, 2200.0f, 5.0f},
    {"thinkpad-p", 1280, 720, 512, 4500.0f, 4.0f}
};

static uint32_t u32le(const unsigned char *b) {
    return ((uint32_t)b[0]) | ((uint32_t)b[1] << 8) |
           ((uint32_t)b[2] << 16) | ((uint32_t)b[3] << 24);
}
static uint64_t u64le(const unsigned char *b) {
    return ((uint64_t)u32le(b)) | (((uint64_t)u32le(b + 4)) << 32);
}
static float f32le(const unsigned char *b) {
    uint32_t bits = u32le(b); float v; memcpy(&v, &bits, 4); return v;
}
static int ler_em(FILE *f, uint64_t pos, void *buf, size_t n) {
    if (fseek(f, (long)pos, SEEK_SET) != 0) return 0;
    return fread(buf, 1, n, f) == n;
}

int main(int argc, char **argv) {
    const char *bin = NULL, *saida = "cpu.ppm";
    Perfil perfil = PERFIS[3];
    float hora = 10.5f, rumo = 0.0f;
    int i;
    for (i = 1; i < argc; i++) {
        if (!strcmp(argv[i], "--bin") && i + 1 < argc) bin = argv[++i];
        else if (!strcmp(argv[i], "--out") && i + 1 < argc) saida = argv[++i];
        else if (!strcmp(argv[i], "--hora") && i + 1 < argc) hora = (float)atof(argv[++i]);
        else if (!strcmp(argv[i], "--rumo") && i + 1 < argc) rumo = (float)atof(argv[++i]) * 0.0174532925f;
        else if (!strcmp(argv[i], "--perfil") && i + 1 < argc) {
            const char *nome = argv[++i]; int achou = 0; size_t k;
            for (k = 0; k < sizeof(PERFIS) / sizeof(PERFIS[0]); k++)
                if (!strcmp(nome, PERFIS[k].nome)) { perfil = PERFIS[k]; achou = 1; }
            if (!achou && strcmp(nome, "auto")) { fprintf(stderr, "perfil desconhecido %s\n", nome); return 1; }
        } else if (!strcmp(argv[i], "shot") || !strcmp(argv[i], "smoke")) {
        } else { fprintf(stderr, "uso: eet-cpu-c shot --bin mundo.bin --perfil sparc-v8 --out cpu.ppm\n"); return 1; }
    }
    if (!bin) { fprintf(stderr, "reserva C99 precisa de --bin mundo.bin\n"); return 1; }
    FILE *f = fopen(bin, "rb");
    if (!f) { perror("abrir mundo"); return 1; }
    unsigned char cab[36];
    if (!ler_em(f, 0, cab, 36) || memcmp(cab, "TMNKWRLD", 8) || u32le(cab + 8) != 2) {
        fprintf(stderr, "mundo TMNKWRLD invalido\n"); return 1;
    }
    uint64_t origem64 = u64le(cab + 20);
    if (origem64 < 2 || origem64 > 65535) { fprintf(stderr, "grade invalida\n"); return 1; }
    long origem = (long)origem64;
    float mundo_m = f32le(cab + 28), mar = f32le(cab + 32);
    int n = origem < perfil.grade ? (int)origem : perfil.grade;
    float *altura = malloc((size_t)n * n * sizeof(float));
    float *rio = malloc((size_t)n * n * sizeof(float));
    unsigned char *cor = malloc((size_t)n * n * 3);
    unsigned char *mascara = malloc((size_t)n * n);
    unsigned char *rgb = malloc((size_t)perfil.largura * perfil.altura * 3);
    if (!altura || !rio || !cor || !mascara || !rgb) { fprintf(stderr, "sem memoria\n"); return 1; }
    uint64_t nn = (uint64_t)origem * (uint64_t)origem;
    int x, y;
    for (y = 0; y < n; y++) for (x = 0; x < n; x++) {
        long io = n == 1 ? 0 : (long)x * (origem - 1) / (n - 1);
        long jo = n == 1 ? 0 : (long)y * (origem - 1) / (n - 1);
        uint64_t k = (uint64_t)jo * (uint64_t)origem + (uint64_t)io;
        int d = y * n + x; unsigned char b[4];
        if (!ler_em(f, 36 + k * 4, b, 4)) return 1;
        altura[d] = f32le(b);
        if (!ler_em(f, 36 + nn * 8 + k * 4, b, 4)) return 1;
        rio[d] = f32le(b);
        if (!ler_em(f, 36 + nn * 20 + k * 3, cor + d * 3, 3)) return 1;
        if (!ler_em(f, 36 + nn * 23 + k, mascara + d, 1)) return 1;
    }
    fclose(f);
    float dia = sinf((hora - 6.0f) / 12.0f * 3.14159265f);
    if (dia < 0.08f) dia = 0.08f;
    if (dia > 1.0f) dia = 1.0f;
    for (y = 0; y < perfil.altura; y++) for (x = 0; x < perfil.largura; x++) {
        int d = (y * perfil.largura + x) * 3;
        rgb[d] = (unsigned char)(90 + 70 * dia);
        rgb[d + 1] = (unsigned char)(140 + 60 * dia);
        rgb[d + 2] = 225;
    }
    float camx = mundo_m * 0.5f, camz = mundo_m * 0.32f;
    float celula = mundo_m / (float)(n - 1);
    int ci = (int)(camx / celula), cj = (int)(camz / celula);
    float olho = altura[cj * n + ci] + 18.0f;
    if (olho < mar + 18.0f) olho = mar + 18.0f;
    float horizonte = perfil.altura * 0.42f, focal = perfil.altura * 0.9f;
    for (x = 0; x < perfil.largura; x++) {
        float t = (float)x / (float)(perfil.largura - 1) - 0.5f;
        float ang = rumo + t * 1.15f, dx = sinf(ang), dz = cosf(ang);
        int topo = perfil.altura; float dist;
        for (dist = perfil.passo; dist < perfil.vista; dist += perfil.passo * (1.0f + dist / 350.0f)) {
            float px = camx + dx * dist, pz = camz + dz * dist;
            int i0 = (int)(px / celula), j0 = (int)(pz / celula);
            if (i0 < 0 || j0 < 0 || i0 >= n || j0 >= n) continue;
            int k = j0 * n + i0;
            if (!mascara[k]) continue;
            int agua = altura[k] < mar || rio[k] > 0.35f;
            float superficie = agua ? mar : altura[k];
            int yy = (int)(horizonte - (superficie - olho) / dist * focal);
            if (yy < topo) {
                float nevoa = dist / perfil.vista; nevoa *= nevoa * 0.72f;
                unsigned char base[3] = {28, 112, 196};
                if (!agua) { base[0] = cor[k * 3]; base[1] = cor[k * 3 + 1]; base[2] = cor[k * 3 + 2]; }
                int c;
                for (y = yy < 0 ? 0 : yy; y < topo && y < perfil.altura; y++)
                    for (c = 0; c < 3; c++) {
                        float ceu = c == 0 ? 150.0f : c == 1 ? 190.0f : 235.0f;
                        float v = base[c] * (0.55f + 0.65f * dia) * (1.0f - nevoa) + ceu * nevoa;
                        rgb[(y * perfil.largura + x) * 3 + c] = (unsigned char)(v > 255 ? 255 : v);
                    }
                topo = yy;
                if (topo <= 0) break;
            }
        }
    }
    FILE *o = fopen(saida, "wb");
    if (!o) { perror("abrir saida"); return 1; }
    fprintf(o, "P6\n%d %d\n255\n", perfil.largura, perfil.altura);
    fwrite(rgb, 1, (size_t)perfil.largura * perfil.altura * 3, o);
    fclose(o);
    printf("cpu-only C99 perfil %s grade %ld amostrado %d quadro %dx%d -> %s\n",
           perfil.nome, origem, n, perfil.largura, perfil.altura, saida);
    free(altura); free(rio); free(cor); free(mascara); free(rgb);
    return 0;
}
