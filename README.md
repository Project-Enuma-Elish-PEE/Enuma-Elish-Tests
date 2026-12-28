# Enuma Elish Tests (EET)

Ferramenta de teste do Project Enuma Elish que junta tudo numa
interface so: servidor e cliente juntos, mundo do Enki, shaders da
Ishtar, geracao de arvores e pacote de transmissao. Pedido da Haruna
para testar as pecas juntas antes de elas entrarem no
Temenanki-Server separado do Client.

O servidor calcula, o cliente recebe pronto. Shader pode ser
entropico porque roda so no servidor, sem precisao bit a bit como o
gerador de mundo. Cache, pacote, hash e compressao continuam exatos
sobre os bytes produzidos.

## Desenho

- `src/lib.rs`: nucleo Rust do EET. Leitor do `.bin` de mundo do
  Enki, fixture sintetica, espalhamento de arvores, servidor
  embutido com cache da Ishtar, composicao das camadas, cliente que
  confere e descomprime o pacote, servidor e cliente TCP em loopback
  e o smoke inteiro.
- `src/main.rs`: comandos `fixture`, `render`, `smoke`, `serve` e
  `cliente`.
- `java/Eet.java`: interface Swing sem dependencias, Java 17 ou
  maior, no mesmo padrao do launcher do Enki: configuracoes a
  esquerda, abas Mapa e Mundos a direita, console embaixo, paineis
  divisiveis e arrastar `.bin` para dentro da janela. A aba Mundos
  lista os `world_*.bin` da pasta do cache igual a do Enki, com
  tamanho e data, filtro, Atualizar e Usar selecionado, duplo clique
  usa e renderiza, sem gerenciador externo. A janela chama o binario
  Rust e mostra a camada pedida.
- Dependencia: a Ishtar vem do repositorio dela na organizacao,
  `Ishtar-Open-Shaders-Processor`, com o nucleo Fortran de tipo, ceu,
  iluminacao e agua. O EET nao copia o shader, ele usa a ferramenta.

## Camadas

- `tipo`: classificacao da Ishtar direto dos campos do mundo.
- `iluminacao`: tipo iluminado pelo sol da hora escolhida.
- `agua`: textura de agua da Ishtar misturada so onde o campo
  `water` do Enki passa da altura, com peso pela profundidade.
- `ceu`: panorama de ceu da Ishtar com o mesmo sol.
- `arvores`: tipo atenuado com copa de cada arvore espalhada, cor por
  especie.
- `composto`: iluminacao mais agua mais arvores, a vista de teste
  completa.

## O que e do Enki

Formato do `.bin`, lido em `Enki-Open-WorldGenerator/src/persist.rs`:
assinatura `TMNKWRLD`, formato 2, chave u64, grade `n` u64, `world`
e `sea` f32 em metros, cinco vetores f32 little-endian (`height`,
`water`, `river`, `temp`, `humid`), cor RGB por celula e mascara u8,
cabecalho de 36 bytes, indice `j * n + i`. O leitor do EET usa as
mesmas validacoes do `load_file` dele e erro limpo em arquivo curto,
truncado ou com assinatura invalida.

Contrato dos campos, lido em `src/terrain/mod.rs`, struct `World`:
grade `n` por `n`, mundo e mar em metros, altura e agua em metros,
rio, temperatura e umidade em 0..1, mascara 1 dentro da forma e 0
fora. Agua seca tem nivel igual ao chao, entao terra seca aqui e
altura acima do mar e maior ou igual ao nivel da agua.

Arvores existem no Enki: `src/terrain/scatter.rs` espalha vegetacao
e animais por aptidao de especie, com mascara de moita, Poisson disk
e camadas de floresta, e `src/tree.rs` gera a planta modular. As
especies de arvore e as tolerancias usadas no EET, faixa de
temperatura, umidade, altitude, inclinacao maxima, margem de agua,
peso e altura real, vem do catalogo do `scatter.rs`: PineTree,
BirchTree, BirchTree_Autumn, CommonTree, PalmTree e Willow.

## O que e proposta do EET

- Espalhamento simplificado de arvores sobre o `.bin` carregado:
  aptidao por tolerancia, moita por ruido de baixa frequencia, nada
  em agua, rio ou fora da forma, distancia minima entre troncos.
  Nao e o scatter do Enki, que tem Poisson disk de verdade, dossel e
  sub-bosque, arbusto, pedra, graminea e animal, e recalcula por
  area no servidor. Nada de arvore fica gravado no `.bin` do Enki.
- Composicao das camadas, mistura da agua por profundidade, copa
  desenhada como marcador circular e cor de copa por especie.
- Hora do dia para elevacao e azimute do sol, conta simples: nasce
  as 6h, culmina ao meio-dia, se poe as 18h.
- Protocolo local servidor para cliente: uma linha com o nome da
  camada, resposta com tamanho u32 little-endian mais o pacote
  comprimido da Ishtar. Ensaio para o Temenanki-Server, nao e o
  protocolo dele.
- Fixture sintetica no formato real do `.bin`, so teste unitario do
  smoke. Nao e saida do Enki e nao e a prova do EET: a prova e o
  mundo real gerado pelo Enki, abaixo. Mundo de verdade entra com
  `--bin` ou pela aba Mundos.

## Como rodar

Um comando so:

```
./run.sh                      compila e abre a interface do EET
./run.sh mundo.bin            abre a interface ja com esse mundo
./run.sh --cache pasta        abre listando os .bin dessa pasta
./run.sh smoke                compila e roda o smoke headless
```

O `run.sh` detecta Rust, Java 17 ou maior e gfortran com OpenMP. Se
faltar gfortran, ele baixa uma toolchain portatil para
`~/.cache/enuma-elish/toolchain`, sem sudo e sem tocar no sistema:
micromamba do micro.mamba.pm e gfortran do conda-forge, cerca de
200 MB de download no linux-64, uma vez so, reaproveitada depois e
compartilhada com a Ishtar. Para mudar o lugar, aponte
`ENUMA_TOOLCHAIN` para outra pasta. Linux e macOS, x86_64 e arm64;
no Windows, use WSL ou instale o gfortran na mao. Rust e Java o
script so detecta, nao instala. Sem argumento e com o Enki clonado
do lado, a interface ja lista o cache dele.

Caminho manual de reserva. Pre-requisitos: Rust, gfortran com OpenMP
para compilar a Ishtar e, para a interface, Java 17 ou maior.

```
cargo build --release
./target/release/eet smoke
./target/release/eet render --seed 7 --hora 10.5 --out amostras
./target/release/eet render --bin caminho/do/mundo.bin --hora 17.5 --out amostras
./target/release/eet fixture --seed 7 --grade 384 --out mundo-teste.bin
./target/release/eet serve --bin caminho/do/mundo.bin --endereco 127.0.0.1:4711
./target/release/eet cliente --endereco 127.0.0.1:4711 --camada composto --out composto.png
cd java && javac -d out Eet.java && java -cp out Eet ../target/release/eet --cache ../../Enki-Open-WorldGenerator/cache
java -cp out Eet --listar-mundos ../../Enki-Open-WorldGenerator/cache
```

Sem `--bin`, o render usa a fixture sintetica e avisa no console.
Na interface, o botao de abrir escolhe o `.bin` do Enki, a semente
muda arvores, ceu e agua, o slider muda a hora do sol e o seletor
troca a camada visivel. Com `--headless`, a interface renderiza e
confere as seis camadas sem abrir janela.

Se o gfortran estiver fora do PATH, aponte `GFORTRAN` para o binario
e garanta `libgfortran` e `libgomp` no caminho de bibliotecas ao
rodar, como na Ishtar.

## Verificacao, numeros reais

Maquina: VM Linux x86_64, 4 nucleos visiveis de AMD EPYC 9D25, AVX2
e AVX-512 disponiveis, cota de CPU compartilhada. Nao e a maquina de
Mateus nem o servidor final.

Prova com o Enki de verdade, compilado e executado aqui:

```
git clone https://github.com/Project-Enuma-Elish-PEE/Enki-Open-WorldGenerator
cd Enki-Open-WorldGenerator
cargo build --release
./target/release/enki gen --seed 7 --size 768 --cache cache
./target/release/eet render --bin cache/world_s7_n768_d73728_r100_6d6ba8d7.bin --seed 7 --hora 10.5 --out amostras
```

- Build do Enki 1.2.3 release em 5m03s. Sem a feature `render` o
  binario nao compila, o `main` usa o `app` do render.
- Mundo real seed 7, grade 768x768, 28960 m de lado, mar 0 m, gerado
  em 1,54 s: `world_s7_n768_d73728_r100_6d6ba8d7.bin`, 14.155.812
  bytes, sha256
  `0e225a767092cb2a5d62914018ff22ae2e54fa31d273f0950a278ed88756e3d4`.
  Tambem grade 384 em 0,37 s para a lista da aba Mundos.
- EET sobre esse `.bin`: terra seca 399.009 celulas, agua 50.296,
  arvores espalhadas 1.842, nenhuma em agua no smoke. Pacotes:
  tipo 278.104 bytes, iluminacao 949.241, agua 559.458, ceu
  140.369, arvores 301.669, composto 769.326.
- Amostras em `amostras/` sao desse mundo real, renderizadas e
  olhadas uma a uma: disco com lagos e rios do Enki, floresta nas
  moitas, agua com especular, ceu com sol e nuvem.
- Interface headless sobre o mesmo `.bin`: 6 camadas conferidas.
  Listagem de mundos headless sobre o cache real do Enki: 2 mundos,
  os de grade 384 e 768, com tamanho em bytes.
- Smoke com 23 checagens, tudo passou, em 429,4 ms. A fixture
  384x384 do smoke e so teste unitario: ida e volta do `.bin`
  exata, 1.305 arvores, pacote servidor para cliente exato nas seis
  camadas com hash conferido, TCP em loopback e erro limpo em `.bin`
  curto, truncado e com assinatura invalida.

## Limites honestos

- Fixture nao e mundo do Enki, e so teste unitario do smoke. A
  prova acima usa `.bin` gerado pelo Enki compilado aqui, seed 7.
  Mundo do cache de Mateus ou da Haruna ainda nao foi aberto.
- Espalhamento de arvores e proposta simplificada, nao o scatter do
  Enki. Copa e marcador no mapa, nao a planta modular do `tree.rs`.
- Vista e mapa 2D de cima. Nao ha cena 3D, chunk, LOD nem camera:
  isso continua no Enki e no Temenanki.
- Janela Swing nao foi aberta na maquina de medicao, que nao tem
  display. Compilacao e headless passaram.
- Servidor TCP e ensaio local em loopback, um cliente por vez, sem
  autenticacao nem streaming de chunk.
- Limiares de bioma da Ishtar e cores de copa sao escolha artistica
  declarada, para ajustar com a Haruna.

## Licenca

AGPL v3, como o Enki, o Temenanki e a Ishtar. Ver `LICENSE`.
