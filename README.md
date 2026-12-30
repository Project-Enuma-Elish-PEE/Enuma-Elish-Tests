# Enuma Elish Tests (EET)

Ferramenta de teste do Project Enuma Elish que junta tudo numa
interface so: servidor e cliente juntos, mundo do Enki, shaders da
Ishtar, arvores e pacote de transmissao. Pedido da Haruna para testar
as pecas juntas antes de elas entrarem no Temenanki-Server separado
do Client.

Responsabilidades, corrigidas pela Haruna e por Mateus em
2026-12-28: o Enki gera o mundo e espalha a natureza, a Ishtar so
mostra, e o EET junta e mostra no 3D. Nada de espalhamento proprio
do EET nem da Ishtar: a versao simplificada que existia aqui foi
removida. A agua apresentada e so da Ishtar, regra, textura, normal,
Fresnel, especular e superficie: o campo `water` do `.bin` e apenas
gabarito de teste da concordancia, nunca entrada.

O servidor calcula, o cliente recebe pronto. Shader pode ser
entropico porque roda so no servidor, sem precisao bit a bit como o
gerador de mundo. Cache, pacote, hash e compressao continuam exatos
sobre os bytes produzidos.

## Quem faz o que

Do Enki, sem copia, pela biblioteca de caminho ao lado:

- Geracao do mundo e formato do `.bin`: assinatura `TMNKWRLD`,
  formato 2, chave u64, grade `n` u64, `world` e `sea` f32 em metros,
  cinco vetores f32 little-endian (`height`, `water`, `river`,
  `temp`, `humid`), cor RGB por celula e mascara u8, cabecalho de 36
  bytes, indice `j * n + i`. O leitor do EET usa as mesmas validacoes
  do `load_file` dele e erro limpo em arquivo curto, truncado ou com
  assinatura invalida.
- Espalhamento da natureza inteiro: `enki::terrain::scatter::scatter`
  com `Params` de seed igual a semente do EET, aptidao por especie,
  moita, Poisson disk, dossel e sub-bosque, arvore, arbusto, pedra,
  graminea e animal. Especie, tipo e altura real vem do catalogo
  dela, `species_name`, `species_kind` e `species_height`.
- Render 3D pelo `enki::render::Renderer` publico: malha do terreno
  em chunks com LOD e recorte por frustum, pipeline de ceu, modelos
  modulares dos props e camera. A superficie de agua dela nao
  desenha aqui: o mundo entregue ao render dela vai com `water`
  igual a `height`, profundidade zero, e a malha de agua dela nasce
  vazia. O terreno le `world.color` por celula como cor de vertice,
  e e ai que a Ishtar entra.
- App puro delegado para `enki::app`: `run`, `shot`, `gen`, `map`,
  `params`, `species` e `plant` sao os mesmos do binario dela.

Da Ishtar, que so mostra:

- Textura e iluminacao do terreno, panorama de ceu e a agua
  inteira: regra da superficie sem o campo `water`, textura de cor,
  mapa de normais, Fresnel de Schlick, especular GGX e nivel por
  celula, pelo mecanismo com cache dela.
- Apresentacao das arvores geradas pelo Enki no mapa:
  `ishtar::desenhar_arvores` com marcas `MarcaArvore` so das arvores
  do scatter dela, celula i/j convertida da posicao em metros e nome
  via `species_name`. Cor de copa e marcador sao apresentacao; onde a
  arvore nasce e decisao do Enki.

Do EET, que junta:

- Servidor embutido que monta o `World` dela a partir do `.bin`
  carregado ou da fixture, chama o scatter real dela e guarda os
  props; composicao das camadas; mistura da agua da Ishtar onde a
  superficie dela tem profundidade, com peso por essa profundidade;
  concordancia contra o gabarito `water` so como teste; hora do
  dia para elevacao e azimute do sol, conta simples, nasce as 6h,
  culmina ao meio-dia, se poe as 18h.
- Modulo 3D em `src/render3d.rs`: substitui `world.color` pela
  textura de iluminacao da Ishtar misturada com a agua dela, gera o
  ceu dela em 1024x512 PNG temporario e aponta `ENKI_SKY` antes de
  `Renderer::new`, desenha a superficie de agua da Ishtar em passe
  proprio depois do render dela, malha dos quads onde a superficie
  dela tem profundidade com textura e normal dela e shader
  `src/agua_ishtar.wgsl`, e converte os props do scatter dela para
  `PropInst`, posicao assentada com `ground_at` menos 0,15, altura
  `species_height` vezes escala vezes `scatter_size`, rotacao dela.
- Laco de janela do `jogar3d` espelhando os controles dela, porque o
  app dela nao expoe injecao de textura nem props locais: no app
  dela props so vem do servidor Temenanki no modo connect e a cor do
  terreno e a que veio no `.bin`. WASD move, Shift corre, Espaco
  pula andando e sobe voando, Ctrl agacha andando e desce voando, F
  alterna andar e voar, roda muda a velocidade, clique captura o
  mouse, Esc libera ou sai, com gravidade, pulo, colisao com subida
  limitada e agua que freia e nada, contas iguais as dela.
- Props por quadro: o scatter do mundo inteiro fica guardado, mas o
  EET passa ao render so uma janela ao redor da camera, contando as
  instancias no console. Andando: tudo ate 700 m e 1 em cada 3 ate
  2500 m, atualizada ao afastar 600 m. Voando: tudo ate 600 m e o
  anel distante vai ate `altura*14` (limitado a 1,5 vez o mundo,
  minimo 2500 m) com passo calculado pela densidade do scatter para
  mirar ~10 mil instancias, entao subir nao manda o mundo inteiro de
  uma vez (antes o voo mandava 1/24 fixo de todo o scatter, 45 mil
  instancias no mundo 1500). A janela e refeita ao mudar o passo ou
  afastar mais que `0,7*(raio-600)` m (1500 a 6000 m). Na visao geral
  do `shot3d`, fora do laco interativo, continua a amostra 1/48.
- Céu do `jogar3d`: o panorama da Ishtar so tem ceu acima do
  horizonte (a metade de baixo e chao preto); o `sky.wgsl` do Enki
  agora usa a mesma nevoa do gradiente procedural abaixo de y=0, em
  vez de mostrar preto quando se voa alto.
- Protocolo local servidor para cliente, uma linha com o nome da
  camada e resposta com tamanho u32 little-endian mais o pacote
  comprimido da Ishtar, ensaio para o Temenanki-Server, e fixture
  sintetica no formato real do `.bin`, so teste unitario do smoke.
  A fixture continua sintetica declarada, mas o scatter sobre ela e
  o real dela.

Proposta para a Haruna: um ponto de ligacao no app dela, props
locais do scatter mais textura externa de terreno e ceu, eliminaria
o laco de janela duplicado do `jogar3d` e ele voltaria a ser
delegacao pura igual ao `run`. O `Renderer` do Enki agora tem LOD de
props/folhagem por tiles (commit no Enki de 2026-12-28), entao a
janela do EET e so um recorte de custo baixo em cima dele.

## Desenho

- `src/lib.rs`: nucleo Rust do EET. Leitor do `.bin`, fixture
  sintetica, servidor embutido com scatter real dela e cache da
  Ishtar, composicao das camadas, cliente que confere e descomprime
  o pacote, servidor e cliente TCP em loopback e o smoke inteiro.
- `src/render3d.rs`: `shot3d` offscreen e `jogar3d` em janela, com
  Ishtar dentro do render dela, arvores do scatter dela e cidade
  do Marduk em passe proprio quando pedida.
- `src/marduk.rs`: leitor OBJ e MTL validado da cidade do Marduk
  Open Structures Generator, grupo `o` e `g` guardado por
  triangulo, manifesto conferido contra a malha com a lista de
  assentamentos, material do MTL mapeado por nome para textura
  procedural da Ishtar e preparo de vertices por grupo e
  material para culling e LOD por assentamento. Cidade generica
  local transpoe para o spawn; cidade gerada com `--bin` para
  um mundo especifico ja vem nas coordenadas dele e entra
  assentada convertida pela origem da janela carregada. O passe e
  `src/cidade_marduk.wgsl`.
- `src/minimapa.rs`: minimapa superior esquerdo e bussola
  compacta inferior do `jogar3d`, dois overlays em alta
  densidade com terreno do mundo inteiro amostrado,
  assentamentos etiquetados, jogador, norte, direcao e
  distancia das estruturas, clique no marcador teleportando
  e recarregando a regiao quando ele esta fora da janela.
  Passe em `src/minimapa.wgsl`.
- `src/streaming.rs`: mundo grande sem OOM. Abertura so pelo
  cabecalho de 36 bytes, regiao por leitura posicionada linha a
  linha, textura da Ishtar por chunk, scatter real dela por area
  com halo de 64 celulas, cache de chunks com teto de bytes
  configuravel e despejo LRU, fila de pedidos com limite e
  deduplicacao, progresso `PROGRESS` com memoria RSS, pico e
  cache. Grade acima de 2048 entra em streaming sozinha em
  `render`, `shot3d` e `jogar3d`: render vira visao geral amostrada
  1024x1024, 3D trabalha sobre a regiao extraida, padrao 1024 no
  `shot3d` e 1536 no `jogar3d`, centro no meio do mundo ou em
  `--centro-i` e `--centro-j`. A interface Java mostra progresso e
  memoria na barra de status.
- `src/main.rs`: comandos do EET `fixture`, `render`, `smoke`,
  `serve`, `cliente`, `shot3d` e `jogar3d`, e comandos do Enki puro
  delegados para `enki::app`.
- `java/Eet.java`: interface Swing sem dependencias, Java 17 ou
  maior, copiando o padrao do launcher do Enki de verdade: toolbar
  com Jogar 3D, Renderizar, Gerar mapas 2D, Parar e Salvar config,
  configuracoes a esquerda com secoes, abas Mapa, Mundos, Natureza e
  Avancado a direita, console embaixo, barra de status, processo
  assincrono, config persistida em `eet.properties`, validacao do
  `.bin` e do executavel, preview ao vivo ao mudar seed e hora e
  arrastar `.bin` ou `.png` para dentro da janela. O botao Jogar 3D
  chama `jogar3d` com seed e hora da interface. A aba Mundos lista
  os `world_*.bin` do cache. A aba Natureza gera a planta pelo motor
  dela. A aba Avancado le `eet params` e passa `--set` ao Jogar 3D.
- Dependencias: a Ishtar vem do repositorio dela na organizacao,
  `Ishtar-Open-Shaders-Processor`. O Enki entra como biblioteca de
  caminho ao lado, `../Enki-Open-WorldGenerator`, igual o Temenanki
  faz com `../../enki`: o repo dela e sha256 e o cargo nao clona
  sha256, entao o `run.sh` clona o Enki ao lado se faltar. `wgpu` 31,
  `winit` 0.30 e `pollster` 0.4 nas mesmas versoes do Cargo dela,
  para o laco do EET falar com o `Renderer` dela. Licenca AGPL v3,
  a mesma dos tres repos.

## Camadas

- `tipo`: classificacao da Ishtar direto dos campos do mundo.
- `iluminacao`: tipo iluminado pelo sol da hora escolhida.
- `agua`: textura de agua da Ishtar misturada so onde a superficie
  dela tem profundidade, com peso por essa profundidade. O campo
  `water` do Enki nao participa, e gabarito de teste.
- `ceu`: panorama de ceu fisico da Ishtar com o mesmo sol e genero de
  nuvem selecionavel, `--genero nome` na CLI e combo na interface,
  padrao cumulus. Os 10 generos mais sem-nuvem vem da Ishtar 0.4.0.
- `arvores`: tipo atenuado com a apresentacao da Ishtar das arvores
  do scatter dela, cor de copa por especie.
- `composto`: iluminacao mais agua mais arvores, a vista de teste
  completa.

## Como rodar

Um comando so:

```
./run.sh                      abre a interface, compila so se faltar ou fonte mudou
./run.sh mundo.bin            abre a interface ja com esse mundo
./run.sh mundo.bin --marduk cidade.obj
                              idem, com a cidade do Marduk no campo dela
                              (--cidade e sinonimo, persiste no fechar,
                              aceita pasta, cidade.obj, cidade-lod1.obj,
                              cidade.bin e manifesto.json)
./run.sh --cache pasta        abre listando os .bin dessa pasta
./run.sh smoke                compila e roda o smoke headless
```

O `run.sh` detecta Rust, Java 17 ou maior e gfortran com OpenMP. Se
faltar gfortran, ele baixa uma toolchain portatil para
`~/.cache/enuma-elish/toolchain`, sem sudo e sem tocar no sistema,
cerca de 200 MB de download no linux-64, uma vez so, reaproveitada
depois e compartilhada com a Ishtar. Para mudar o lugar, aponte
`ENUMA_TOOLCHAIN` para outra pasta. Linux e macOS, x86_64 e arm64;
no Windows, use WSL ou instale o gfortran na mao. Rust e Java o
script so detecta, nao instala. Sem argumento e com o Enki clonado
do lado, a interface ja lista o cache dele.

Caminho manual de reserva. Pre-requisitos: Rust, gfortran com OpenMP
para compilar a Ishtar e, para a interface, Java 17 ou maior.

```
cargo build --release
./target/release/eet smoke
./target/release/eet render --bin caminho/do/mundo.bin --seed 7 --hora 10.5 --out amostras
./target/release/eet stream --bin caminho/do/mundo.bin --lado 1024 --chunk 512 --cache-mb 256 --fila 8 --out amostras-stream
./target/release/eet fixture-stream --grade 8100 --seed 7 --out mundo-sintetico-8100.bin
./target/release/eet shot3d --bin caminho/do/mundo.bin --seed 7 --hora 10.5 --out amostras
./target/release/eet shot3d --bin caminho/do/mundo.bin --marduk pasta-do-marduk --out amostras
./target/release/eet jogar3d --world-file caminho/do/mundo.bin --cidade saida/cidade.obj
./target/release/eet jogar3d --world-file caminho/do/mundo.bin --seed 7 --hora 10.5 --walk --speed 8 --mesh 1024
./target/release/eet fixture --seed 7 --grade 384 --out mundo-teste.bin
./target/release/eet serve --bin caminho/do/mundo.bin --endereco 127.0.0.1:4711
./target/release/eet cliente --endereco 127.0.0.1:4711 --camada composto --out composto.png
cd java && javac -d out Eet.java && java -cp out Eet ../target/release/eet --cache ../../Enki-Open-WorldGenerator/cache
```

Sem `--bin`, render e 3D usam a fixture sintetica e avisam no
console. `eet run --world-file mundo.bin --walk` continua existindo
como app puro dela, sem Ishtar e sem props locais, para comparar.
Quadro 3D dela sem janela sai pelo `shot` delegado, com
`--eye/--target`.

Se o gfortran estiver fora do PATH, aponte `GFORTRAN` para o binario
e garanta `libgfortran` e `libgomp` no caminho de bibliotecas ao
rodar, como na Ishtar.

## Desempenho da interface, medido

Mundo de 51 MiB, grade 1493, nesta VM. Antes: abrir pelo run.sh
pagava teste de gfortran, cargo build e javac a cada vez, cerca de
3,1 s aqui, e cada render ao vivo era processo novo carregando o
.bin, scatter inteiro de 637 mil props em 738 ms, superficie em
252 ms, seis camadas em grade cheia, pacote regenerando cada
camada e PNG de 8,6 MB por camada decodificado na EDT em 121 ms.
Render completo: 5,7 s aqui, cerca do dobro no processador de
Mateus em single-core, com os botoes desabilitados no caminho.

Depois: run.sh pula cargo e javac quando binario e classe estao
atuais e reaproveita o carimbo do teste de gfortran. A interface
usa servidor de preview persistente, `eet preview-server`, que
carrega mundo, scatter e superficie uma vez, cerca de 1,0 s aqui,
e atende so a camada visivel em 384, ceu em 192x96, com campos
amostrados e overlay de arvores em cache. Pedido durante outro
vira pendente e so o ultimo vale. Composto ao vivo medido em
27 a 79 ms por pedido aqui, tipo em 46 ms, ceu cumulus em
132 ms. Seed nova refaz so o scatter, cerca de 650 ms aqui.
Decode de imagem fora da EDT, escala cacheada por tamanho, log
em lote e lista de mundos sem stat por pintura.

Limite: janela nao abriu nesta maquina, sem display. Tempos sao
de processo e de operacao headless, nao de quadro na tela dele.
Jogar 3D continua pagando o preparo inteiro ao abrir, scatter,
textura de terreno em grade cheia e ceu 1024x512, porque e o
render dela com o mundo inteiro da regiao.

## Verificacao, numeros reais

Maquina: VM Linux x86_64, cota de CPU compartilhada, sem display e
sem GPU. O 3D offscreen rodou com lavapipe, llvmpipe como Vulkan de
software. Nao e a maquina de Mateus nem o servidor final.

Mundo real gerado pelo Enki compilado aqui, seed 7, grade 768x768,
28960 m de lado, mar 0 m:
`world_s7_n768_d73728_r100_6d6ba8d7.bin`, terra seca 399.009
celulas, agua 50.296.

Ishtar dentro do Enki com arvores, medido em 2026-12-28:

- Ishtar atualizada no `Cargo.lock` para o commit
  `fd8e64a5bd273c235df01445dd666bedd8c74399`, ceu fisico com ozonio e
  nuvem volumetrica dos 10 generos, pacote v3 com cabecalho de 52
  bytes e genero no pacote. O cliente do EET le o cabecalho novo.
- Scatter real dela sobre esse mundo, seed 7: 260.130 props no
  total, 108.652 arvores, BirchTree 46.716, CommonTree 46.206,
  BirchTree_Autumn 8.442, PineTree 6.647, PalmTree 641. Nenhuma
  arvore em agua, conferido nos campos no smoke.
- `shot3d` inteiro em 8,6 s, tres quadros 960x540 olhados um a um,
  textura da Ishtar e arvores visiveis andando e perto da moita:
  visao geral com 5.420 instancias de props no quadro, amostra de 1
  em 48 do mundo inteiro, 131 chunks desenhados; andando no spawn
  com 3.284 instancias na janela de 1500 m e 54 chunks; perto da
  moita mais densa do scatter dela, 33 arvores em 250x250 m em torno
  de (24121, 473, 8114), com 1.141 instancias na janela de 900 m e
  18 chunks. Diferenca media de cor contra o quadro sem Ishtar na
  mesma camera da visao geral, cor original do `.bin` e ceu
  procedural dela: 13,07 por canal, escala de 0 a 255. Amostras em
  `amostras/3d-ishtar-visao-geral.png`,
  `amostras/3d-ishtar-andando.png` e
  `amostras/3d-ishtar-arvores.png`. As amostras antigas
  `amostras/3d-*.png` sem Ishtar ficam para antes e depois.
- Camadas 2D do mesmo mundo com o scatter real: pacotes tipo
  278.104 bytes, iluminacao 949.241, agua 559.458, ceu 140.369,
  arvores 494.906, composto 522.507. A floresta do mapa satura,
  porque sao 108.652 copas marcadas numa textura de 768x768.
- Render do mundo real seed 7 com `--genero cumulonimbus`: camada ceu
  512x256 em 531,7 ms, pacote 120.397 bytes, amostra em
  `amostras/ceu.png`. Smoke com ceu cumulus padrao: camada ceu em
  578,0 ms, pacote servidor para cliente exato com 98.611 bytes.
- Smoke com 28 checagens em 1.290,9 ms, tudo passou: fixture 384x384
  com scatter real dela sobre ela, 34.594 props e 13.460 arvores,
  BirchTree 4.040, BirchTree_Autumn 724, CommonTree 6.664,
  PalmTree 2.032, nenhuma arvore em agua, marcas da Ishtar so das
  arvores, ida e volta do `.bin` exata, pacote servidor para cliente
  exato nas seis camadas com hash conferido, TCP em loopback, erro
  limpo em `.bin` curto, truncado e com assinatura invalida e camera
  3D dela.
- Janela do `jogar3d` nao abre nesta maquina, que nao tem display:
  compilou e o caminho inteiro, mundo, scatter, cor, ceu, props,
  chunks e movimento espelhado, foi provado pelo `shot3d` offscreen
  com o mesmo `Renderer` dela. Java nao compilou aqui por falta de
  JDK nesta maquina; a mudanca do botao e so o comando montado.

Historico anterior, antes da correcao de responsabilidades: build do
Enki 1.2.3 release em 5m03s, mundo seed 7 grade 768 gerado em 1,54 s,
14.155.812 bytes, sha256
`0e225a767092cb2a5d62914018ff22ae2e54fa31d273f0950a278ed88756e3d4`,
quadros 3D offscreen pelo `shot` dela com 0 instancias de props,
porque no app dela props so vem do servidor no modo connect.

Agua so da Ishtar, mundo real seed 7 grade 768: superficie dela com
52329 celulas, concordancia contra o gabarito `water` com precisao
0,927, revocacao 0,964, acuracia 0,987 e IoU 0,896. Malha da
superficie com 64365 vertices e 116816 triangulos, quadros
`shot3d` 960x540 olhados um a um com a agua dela azul sobre lagos e
rios, diferenca media de cor contra o quadro sem Ishtar de 18,62
por canal. Na fixture do smoke, 58773 celulas, precisao 0,952,
revocacao 1,000, acuracia 0,974 e IoU 0,952. O quadro offscreen
rodou com SwiftShader como Vulkan de software nesta maquina.

Otimizacao de desempenho do EET e da Ishtar, 2026-12-28:

- `src/render3d.rs`: o ceu do 3D fica em 1024x512 (resolucao cheia:
  a meia resolucao/atenuacao do ceu na Ishtar foi revertida a pedido
  da Haruna, qualidade maxima) e o PNG temporario e reaproveitado por
  seed/hora/genero, sem regravar quando ja existe (cache v3).
  `AguaIshtar` usa LOD por stride respeitando `--mesh` (um vertice a
  cada `stride` celulas, ultimo indice sempre incluido): no mundo
  1500 com `--mesh 1024` a malha caiu de 248.233 vertices/480.416
  triangulos para 62.315 vertices/110.676 triangulos (estrato 2,
  grade amostrada 751 de 1500). Props ganharam janela com LOD
  (`props_janela`): tudo ate perto, uma em cada `passo` na coroa ate
  longe; no `shot3d` 600/1500/2 andando e 400/900/2 na moita; no
  `jogar3d` andando 700/2500/3.
- `src/lib.rs`: `textura_terreno_ishtar` em mundo acima de 1024
  celulas por lado gera a iluminacao/agua na grade amostrada de 1024
  (campos do preview) em vez de `n x n`; o render 3D reamostra
  bilinear para a cor do mundo. `src/main.rs`: `render` e
  `preview-server` em mundo acima de 1024 usam sempre o caminho
  amostrado, com lado limitado a 1024, nunca a grade cheia.
- Ishtar local: `Cargo.toml` usa `[patch]` para o clone ao lado
  `../Ishtar-Open-Shaders-Processor` e o `run.sh` clona a Ishtar para
  la se faltar, do mesmo jeito que ja fazia com o Enki. As
  otimizacoes do Fortran dela estao descritas no README da Ishtar;
  `Cargo.lock` agora aponta a Ishtar local.
- Medido no mundo real 1500x1500
  (`world_s7_n1500_d281250_r100_40e97a70.bin`, 1.080.062 props,
  355.073 arvores): `shot3d` inteiro em 2,04 s (antes 8,6 s no mundo
  768 com o mesmo caminho), visao geral 699,9 ms, andando 279,5 ms
  com 8.227 props/447.444 tufos na janela 600/1500/2, moita 124,1 ms
  com 2.603 props/146.556 tufos. O `render` composto com `--lado
  1500` agora gera 1024x1024 em 1.004,6 ms de camada (171 ms de
  geracao da textura + carregar/scatter) em vez de 1500x1500.
- Smoke segue com 34 checagens em 686,4 ms, tudo passou; a fixture
  384 do `shot3d` fecha em 483,0 ms. Os tempos de `shot3d` e de geracao
  de ceu acima foram medidos com o ceu otimizado; depois da restauracao
  da qualidade maxima do ceu (Ishtar em resolucao cheia, 16 a 32 passos
  de nuvem e Simpson) o ceu volta ao custo anterior, sem mudar o resto.
- Com o LOD de props/folhagem do Enki (tiles de 512 m, frustum culling,
  3 LODs de tufo) o mesmo mundo 1500 caiu para: visao geral 255,5 ms,
  andando 107,0 ms, moita 63,3 ms e `shot3d` inteiro 0,95 s; na
  fixture 384, andando 66,9 ms -> 33,5 ms, moita 47,3 ms -> 32,8 ms.
  Diferenca de cor contra o quadro anterior na mesma camera: 0,01 na
  visao geral e 0,23 por canal em andando (p99 zero).

Streaming de mundo grande, medido em 2026-12-28 com fixture
sintetica declarada no formato real, grade 8100x8100, 12 km por
12 km, arquivo de 1.574.640.036 bytes, 1501,7 MiB, o padrao de
qualidade da Haruna. Pico RSS por `wait4` e `ru_maxrss`, mesmo
numero do `/usr/bin/time -v`, que nao existe nesta VM de 7,8 GiB:

- Gerar a fixture em streaming, linha a linha: 25,3 s, pico
  13,8 MiB.
- Abrir e renderizar regiao 1024x1024 do centro, 4 chunks de 512,
  cache com teto de 256 MiB: 4,1 s, pico 97,0 MiB, cache final
  61,5 MiB, 12.257 props das areas e 667 arvores. Amostras em
  `amostras-stream/composto-regiao.png` e
  `amostras-stream/tipo-regiao.png`, olhadas uma a uma. O relevo
  sintetico e escuro e molhado demais, e fixture, nao mundo dela.
- `render` das seis camadas em visao geral amostrada 1024x1024:
  26,0 s, pico 121,1 MiB, quase tudo no ceu cumulus da Ishtar.
  Amostras em `amostras-stream/visao-geral/`.
- `shot3d` sobre regiao 1024x1024 extraida: extracao, scatter da
  area e preparo da Ishtar com pico de 137,0 MiB ate a inicializacao
  da GPU. Nesta VM sem Vulkan de software carregavel o quadro 3D
  nao renderizou e o comando saiu com erro limpo de adapter, sem
  OOM. Na maquina com GPU o `Renderer` dela recebe so a regiao.
- Mundo pequeno continua igual: smoke com 34 checagens, incluindo
  abertura so pelo cabecalho, regiao igual ao corte do mundo
  carregado, cache LRU despejando no teto, fila com limite e
  amostra. Pico do smoke 35,4 MiB.

## Limites honestos

- Fixture nao e mundo do Enki, e so teste unitario do smoke, com
  scatter real dela sobre ela. A prova acima usa `.bin` gerado pelo
  Enki compilado aqui, seed 7. Mundo do cache de Mateus ou da Haruna
  ainda nao foi aberto.
- A regra da agua da Ishtar nao copia a hidrologia do Enki:
  concordancia de 0,987 de acuracia e 0,896 de IoU contra o
  gabarito no mundo seed 7, com lago sem sorteio e profundidade de
  rio artistica. Onde ela discorda do gabarito, a agua mostrada e a
  dela, nao a dele.
- Movimento do `jogar3d` e espelhado, nao o app dela rodando: a
  malha, os chunks, o ceu e os modelos sao dela, a agua e da
  Ishtar e o laco de janela e do EET. A proposta de ponto de
  ligacao para a Haruna esta na secao de responsabilidades.
- Props por quadro sao janela ao redor da camera ou amostra na visao
  geral, nao o scatter inteiro de uma vez, porque o `set_props` dela
  nao recorta por distancia. O scatter completo fica guardado e
  contado, e a janela anda com o jogador.
- Modelos de prop que nao sao modulares, pedra, graminea, animal e
  cacto, dependem dos assets de natureza dela, que nao vieram no
  clone: sem asset o render dela pula a instancia. Arvore e arbusto
  modular aparecem, como nas amostras.
- Janela Swing e janela 3D nao foram abertas na maquina de medicao.
  Compilacao Rust, smoke e quadros 3D offscreen passaram.
- Servidor TCP e ensaio local em loopback, um cliente por vez, sem
  autenticacao nem streaming de chunk pela rede.
- Streaming 3D anda dentro da regiao extraida, 1536 celulas no
  `jogar3d`: atravessar o mundo inteiro pedindo regiao nova ao
  cruzar a borda ainda nao existe. Scatter por area enxerga
  coordenada local, entao nao e bit a bit o scatter do mundo
  inteiro: proposta para a Haruna e scatter com origem de mundo
  no Enki. Superficie de agua por chunk tambem decide lago dentro
  do chunk, com halo so no scatter.
- Limiares de bioma e cores de copa da Ishtar sao escolha artistica
  declarada, para ajustar com a Haruna.

## Sombra, fluxo e sol 0.5.0

Camadas novas `sombra` e `fluxo` na interface e na CLI. Sol por
latitude -20 e dia 80 declarados, sombra de montanha e de copas
com cache por hora e lado, composto e terreno do 3D com a mesma
visibilidade, agua do 3D com fluxo por vertice advectando normal
e espuma, Fresnel, Snell, Beer-Lambert, caustica aproximada
declarada e brilho do sol. Medido nesta VM, fixture grade 768 e
preview 384: fluxo inicial 248 ms com maxima de 6,00 m/s pelo
teto declarado e media molhada 0,116 m/s, composto primeiro
109,6 ms, troca de hora 78,4 ms, composto em cache 21,4 ms,
sombra 84,5 ms, fluxo 4,6 ms. Antes, composto preview sem sombra
nem fluxo era 44,9 ms na mesma fixture. Regiao 1024 de mundo
sintetico grade 3000 por streaming: pico de 97 MiB. Janela e
quadro 3D nao verificados aqui, sem display nem GPU nesta VM.

Apresentacao artistica do ceu, camada declarada sobre a fisica a
pedido de Mateus por dica de amigo dele: saturacao e contraste
exagerados, azul mais vivo, sol amarelo e vermelho fortes no
nascer e por, gradiente colorido estilo No Game No Life, padrao
ligado e desligavel com `ISHTAR_CEU_FISICO=1`. Fisica e radiancia
validada nao mudam; o exagero entra depois do mapeamento de cor.
Amostras antes e depois no EET, `amostras/ceu-17h-antes.png` e
`amostras/ceu-17h-depois.png`.

## Agua se movendo e quedas 0.6.0

Vazao visivel, correcao de Mateus: superficie do 3D advecta
normal, espuma e cor pelo campo de fluxo em duas fases com
mistura, sem salto de ciclo, e lago quase parado ganha deriva de
vento. Tempo de animacao avanca no laco do `jogar3d` sem
recalcular superficie nem fluxo. Quedas detectadas pela Ishtar
ganham lamina curva com listras descendo na velocidade de
Torricelli do pe, goticulas balisticas por instancia com
nascimento proporcional a raiz da vazao, respingo e espuma no pe,
morte no impacto, teto de 20000 goticulas e 512 bordas agrupadas,
LOD por distancia na GPU e desligavel. Controles na interface:
animacao liga e desliga, velocidade do tempo e goticulas, tudo
persistido em `eet.properties` e passado ao `jogar3d`. Camadas
`agua`, `composto` e `fluxo` animam pelo timer da interface e
pelo comando `animacao`, sequencia de quadros com diferenca
medida entre tempos.

Medido nesta VM sem GPU, fixture grade 384: 634 bordas de queda,
133 agrupadas com lamina, 19932 goticulas do teto de 20000,
geometria gerada uma vez em 0,3 ms e custo por quadro so de GPU,
sem passo de CPU nem upload. Sequencia de 0,5 s em 0,5 s:
camada `fluxo` diferenca media de 1,30 por canal entre quadros e
1,7 ms por camada, `composto` 2,59 por canal e 23 a 85 ms por
camada no preview 384. Amostras em `amostras/animacao/`. Regiao
1024 de mundo sintetico grade 3000 por streaming preparou em
pico de 162 MiB e parou em erro limpo de adapter, sem GPU aqui:
janela, quadro 3D e custo de GPU por quadro nao verificados
nesta maquina, WGSL validado com naga. `shot3d --sequencia N`
grava a sequencia 3D com diferenca medida onde houver GPU.

## Agua toda se movendo, sem cara de SVG 0.7.0

Correcao de Mateus com print: goticula era bolinha dura e lamina
era retangulo com grade de seno. Agora goticula e macia, alfa
gaussiano sem borda, menor e com arrasto do ar por tamanho, gota
pequena com tau curto virando nevoa. Lamina e malha irregular com
jitter, ruido descendo e acelerando, borda desfazendo com erosao
de ruido e espuma no pe integrada. Nada de listra periodica.

Movimento em toda a agua pelo hibrido dos especialistas anonimos:
rio e escoamento na grade de aguas rasas com Manning, normais
arrastadas em duas fases f1 = frac(t/T), f2 = frac(t/T + 0,5),
w1 = 1 - |2 f1 - 1|; lago e mar com soma de Gerstner de vento,
dispersao omega^2 = g k tanh(k h), Hs = 0,0016 U sqrt(F/g) com
pista de 500 m exagerado para leitura visual e limitado pela
altura de onda da interface; queda em particulas com massa
trocando com a grade, Np = rho q dz dt / mp, arrasto
dv/dt = g - (v - v_ar)/tau e espuma decaindo exp(-t/tau_f).
Quebra na margem rasa e espuma de crista por ruido advectado.
Controles novos persistidos: direcao do vento, forca do vento e
altura da onda, CLI `--vento-dir`, `--vento-forca` e
`--altura-onda`. Simplificacao declarada: Gerstner e normais so
desenham e nao empurram a agua; onda interagindo com margem ou
objeto pediria modelo dispersivo tipo Boussinesq.

Medido nesta VM sem GPU: sequencia de 0,5 s, camada `agua`
diferenca media de 2,97 por canal, `composto` 2,59 e `fluxo`
1,55 com ruido no lugar da listra; smoke com fluxo t0 para t1
2,502 e agua 2,736 por canal; 133 bordas agrupadas, 19932
goticulas, geometria em 0,6 ms. Amostras em `amostras/agua-toda/`.
Janela e quadro 3D nao verificados aqui, sem display nem GPU,
WGSL validado com naga e Java compilado com JDK 27.

## Nuvem no pe da queda 0.8.0

Correcao de Mateus: particula de caida e no final da queda, na
area mais baixa, e deve parecer nuvem. Distribuicao nova das
instancias: cerca de 78% nuvem no pe, 12% respingo curto e 10%
gota em voo discreta, lamina com alfa menor. A nuvem nasce no
impacto com nascimento proporcional a raiz da vazao, sobe
devagar com arrasto forte, expande de 0,75 a 2,25 vezes o raio,
deriva com fase por semente e dissolve com envelope senoidal.
Vida de 1,8 a 4,7 s, raio inicial de cerca de 0,17 a 1,45 m
escalado pela vazao, alfa baixo por instancia para a soma de
muitas massas virar nuvem sem bolinha legivel.

Entropia maior e gradificacao menor: cada atributo sai de um
fluxo hash deterministico independente, posicao soma tres
uniformes, quad gira por semente e tempo lento, fragmento
corroi a gaussiana com ruido em tres escalas e fase por
semente. Sem eixo comum, sem padrao repetido visivel.

Ondulacoes intocadas: sequencia da camada `agua` regenerada
com hash identico a de `amostras/agua-toda/`, diferenca media
de 2,97 por canal entre quadros de 0,5 s, como antes.

Entropia das ondas, receita dos especialistas anonimos sem
quebrar a ondulacao aprovada: 64 ondas com lambda de 0,5 a 40 m
sorteado em escala logaritmica, amplitude de Pierson-Moskowitz
com U = 5 m/s, direcao espalhada em torno do vento aceita por
cos^8(dtheta/2), fase uniforme, tudo sorteado uma vez com
semente fixa e tabela no shader. Variancia da tabela
0,017612 m2 contra integral do espectro 0,017772 m2, Hs de
0,53 m em mar aberto, escala do mundo em metros. No desenho a
amplitude e escalada para o RMS aprovado antes, variedade sem
aumentar altura. Distorcao de dominio com fbm quebra o
alinhamento das cristas, rajada modula onda curta em areas
lisas e crespas andando com metade do vento, fade de
horizonte por tamanho de pixel evita listrado ao longe e
Qi = 0,7/(ki Ai 64) mantem soma Qi ki Ai = 0,7, abaixo de 1.
Onda curta tambem entra na normal por fragmento. Custo: 64
iteracoes por vertice de agua e 26 por fragmento, so GPU, sem
passo de CPU. Quadro 3D nao verificado aqui, sem GPU, WGSL
validado com naga.

## Tempo atmosferico 0.9.0

Ceu pelo tempo da Ishtar 0.8.0 no EET: preset `manual` mantem o
genero escolhido, `convectivo`, `tempestade`, `frente`, `cirrus`
e `limpo` juntam os generos candidatos coexistindo, com
temperatura, umidade baixa, media e alta, CAPE e avanco de tempo
simulado em segundos nos controles persistidos da interface.
CLI `--tempo-atm preset` mais `--temp`, `--ur-baixa`, `--ur-media`,
`--ur-alta`, `--cape` e `--dt-sim`, valendo em render, preview
persistente, shot3d, jogar3d e visao geral de mundo grande. O
cache de ceu do 3D subiu para v5 com hash de todos os parametros
do tempo na chave, preservando o cache da Haruna: panorama
1024x512 gera uma vez por chave e reaproveita.

Smoke novo cobra tres presets distintos em 192x96 e repeticao
vindo do cache da Ishtar, com tempo de cada um nas linhas.
Amostras dos cenarios e antes e depois dos ajustes visuais na
Ishtar, `amostras/tempo-atm/`. Janela e quadro 3D nao verificados
aqui, sem display nem GPU; Java compilado com JDK 27.

## Ceu sem granulacao 0.10.0

Ishtar 0.9.0 no EET, correcoes dos amigos especialistas
trazidas por Mateus em 2026-12-29, credito generico: jitter
azul deterministico com acumulacao deterministica perto do
Sol no panorama estatico, fase por ordem de espalhamento
com g_n igual a 0,8 vezes 0,5 elevado a n, passos e tau ate
o Sol adaptativos, topo de Cu e Cb pelo perfil simples da
parcela e ferramenta de calibracao METAR com dados reais do
SBKP na Ishtar, sem constante promovida sozinha. Numeros de
granulacao, tempos por preset, casos de topo e calibracao
no README da Ishtar, secao 0.9.0.

O que a Haruna tinha fica preservado: panorama de ceu
1024x512 em resolucao cheia, cache de ceu com hash dos
parametros do tempo, LOD de props e janela de voo
adaptativa. O cache de ceu subiu para v6 so para invalidar
o panorama anterior as correcoes, mesma chave e mesmo
reaproveitamento. O `run.sh` dos dois repos passou a
enxergar mudanca no Fortran da Ishtar ao decidir compilar,
para smoke nao rodar binario velho depois de atualizar.

Smoke do EET com os presets de tempo e repeticao vindo do
cache, amostras offscreen da Ishtar olhadas uma a uma.
Janela e quadro 3D nao verificados aqui, sem display nem
GPU.

## Astronomia 0.11.0

Ceu astronomico da Ishtar 0.11.0 no EET, receita dos amigos
especialistas trazida por Mateus, credito generico: efemeride
de Kepler posiciona sois e luas, rotacao do planeta com
inclinacao de eixo e latitude, estrelas de magnitude e cor de
Planck, galaxia e nebulosa em panorama inercial em cache,
composicao atras da atmosfera e da nuvem. Cores fortes, claras
e chamativas para a Haruna, com exagero artistico declarado
na Ishtar: escala dos discos, fluxo das estrelas e ganhos de
galaxia e nebulosa. `ISHTAR_CEU_FISICO=1` desliga a
apresentacao exagerada. Fisica, cache e pacote exatos nao
mudam.

Presets `noite-limpa`, `dois-sois`, `lua-cheia`, `galaxia` e
`por-do-sol-lua`, mais `desligada` na interface. Com preset
ativo, a efemeride manda no panorama e todos os sois somam:
sombra calculada por sol com varredura no azimute de cada um,
Vk fracao do disco visivel entrando em terreno, copas, agua
2D e 3D, brilho e raios crepusculares, luz direta somada por
sol com cor e intensidade relativas. Limite antigo de sombra
so do sol principal removido em 2026-12-29 pela correcao dos
amigos. Cache de sombra recalcula so quando o sol move mais
de 0,25 grau. Sem preset, o caminho
antigo fica intacto: hora do sol esferico declarado, e o smoke
cobra o ceu desligado igual ao de antes, byte a byte no hash.

Controles na interface Java, secao Astronomia, persistidos em
`eet.properties`: combo de preset, tempo a mais em dias e fase
de rotacao a mais em radianos, somando ao preset sem trocar de
cena. Valem no preview persistente, no render de mapas e no
jogar3d. CLI em todos os comandos do EET:

    ./target/release/eet render --astronomia noite-limpa --camada ceu
    ./target/release/eet render --astronomia dois-sois --astro-dt 1.5 --astro-dfase 0.3
    ./target/release/eet shot3d --astronomia lua-cheia --out amostras
    ./target/release/eet jogar3d --astronomia galaxia

`--astro-dt` e `--astro-dfase` somam ao preset; `--astro-t`,
`--astro-fase`, `--astro-lat` em graus, `--astro-estrelas`,
`--astro-ganho-galaxia` e `--astro-ganho-nebulosa` ajustam o
valor absoluto. Render, preview, shot3d, jogar3d, regiao em
streaming e visao geral de mundo grande consomem o mesmo ceu
astronomico. No 3D o panorama 1024x512 entra pelo `ENKI_SKY`
como antes, com o cache de ceu subindo para v8 e o hash da
astronomia inteira na chave, t e fase incluidos: preset ou
tempo novo nunca reusa panorama velho, e o que a Haruna tinha
fica preservado, resolucao cheia, LOD de props e janela de voo
adaptativa. A chave completa do cache da Ishtar tambem inclui
a astronomia, e o cache de sombra do EET chaveia pela
astronomia com t e fase quantizados.

Dependencia: a Ishtar continua git com patch para o clone ao
lado, padrao do repo. Enquanto a 0.11.0 nao sobe, o patch
consome o working tree ao lado; depois do push dela, a
dependencia git resolve a 0.11.0 e o patch so mantem o clone
ao lado como fonte, com o `run.sh` clonando se faltar.

Medido nesta VM, fixture grade 384: smoke com 58 checagens em
cerca de 8,0 s, cinco presets de ceu 192x96 distintos entre
200 e 360 ms cada, repeticao do cache em 0,01 ms, tamanho novo
acertando o panorama de astros, exposicao do fundo 1,000 na
noite e 0,039 nos dois sois, sol principal dos dois sois a
30,7 graus de elevacao com intensidade relativa 0,635, sombra
da noite zerada e composto da noite diferente do dia. Render
512x256: ceu noite-limpa em 952 ms e dois-sois em 2714 ms,
composto em cerca de 110 ms nos dois. Preview persistente:
ceu noite em 878 ms na primeira vez e composto dois-sois em
37 ms. Regiao 256 em streaming com dois sois em 302 ms. As
amostras `amostras/astronomia/noite-limpa/` e
`amostras/astronomia/dois-sois/` foram olhadas: noite com
estrelas, faixa azul da galaxia, nebulosa vermelha e nuvens
escuras sobre horizonte laranja, terreno composto mais escuro
e azulado; dois sois de dia com azul forte, brilho dos sois
atras da nuvem e agua mais clara. Janela e quadro 3D nao
verificados aqui, sem display nem adapter de GPU nesta VM: o
shot3d preparou mundo, astronomia e panorama v8 dos dois
presets e parou em erro limpo de adapter. Relogio do simulador, nao do jogo: pausa, velocidade de 1 a
86400 e passo, nas interfaces persistido e na CLI com
--relogio-velocidade, --relogio-pausado e --passo-tempo.
Tempo simulado alimenta hora do sol, efemeride, clima com
vento acumulado e transicao de cobertura, agua e sombra por
sol, com cache por chave de tempo. No jogar3d o ceu regenera
em segundo plano a cada 600 s simulados e troca panorama e
sois da agua sem travar o quadro, teclas P pausa, colchetes
mudam a velocidade e ponto avanca 10 min; declarado: cor e
sombra do terreno no voo seguem do preparo inicial. Comando
tempo renderiza ceu e composto a cada passo acelerado.
Editor de ceu completo nas interfaces da Ishtar e do EET,
persistido: quantidade de sois e luas, intensidade de
galaxia, nebulosa, estrelas e luar, exposicao, cor forte
artistica, clima e tempo acelerado, padroes dos presets,
limites validados, CLI equivalente e hash de cache incluindo
tudo. Olhar para cima corrigido com passe de ceu proprio do
EET usando a base verdadeira da camera, sem alterar o repo
do Enki; polo do panorama sem leque na Ishtar. Janela e
quadro 3D nao verificados aqui, sem display nem adapter de
GPU nesta VM.

## Barra de progresso sem piscar 0.12.1

Bug relatado por Mateus em 2026-12-29 com print da barra de
status, hora 12,2h, camada composto, memoria 59 MiB: a barra
piscava como se carregasse varias coisas muito rapido e nao
acompanhava o fluxo real. Causa medida no codigo: o timer da
agua pede preview a cada 180 ms, cada pedido ligava a barra
indeterminada com texto "preview...", cada DONE desligava,
punha 100 e texto novo com os ms, e o pedido pendente religava
tudo no mesmo instante. Preview composto medido nesta VM em
18 a 80 ms por quadro depois do primeiro, entao o ciclo
alternava varias vezes por segundo. Status e tabela de camadas
tambem eram reescritos a cada DONE.

Correcao: maquina de estados FluxoProgresso na interface.
Tarefa tem identidade, pedido substituido na mesma tarefa nao
reinicia valor nem texto, fracao so anda para frente, pintura
em lote no maximo a cada 100 ms, linhas PROGRESS de thread
leitora coalescidas guardando so a ultima, e conclusao com
periodo de graca de 450 ms, maior que o periodo do timer da
agua. Quadro seguinte na graca cancela a conclusao e a barra
segue estavel; no silencio ela completa em 100, mostra o texto
final e limpa. Memoria e cache sao rotulo separado, so mudam
quando o texto muda e nao redesenham a barra. Timer da agua
nao pede preview durante processo do motor.

Verificacao headless com sequencia simulada do bug, dez
quadros a cada 180 ms com DONE em 60 ms: 1 pintura no fluxo
continuo contra 20 alternancias do desenho antigo, conclusao
so depois do silencio, rajada de 1000 linhas de progresso do
motor coalescida e fracao fora de ordem sem andar para tras.
Roda com `java -cp java/out Eet --teste-progresso`. Interface
compilada com JDK 21 nesta VM; janela nao aberta aqui, sem
display, prova visual e na maquina de Mateus.

## Relogio do simulador no preview 0.12.2

Bug relatado por Mateus em 2026-12-29: velocidade do tempo em
86400 no relogio do simulador, as nuvens nao mexeram e ficou
12h o teste inteiro. Reproduzido headless com pedidos reais ao
preview-server, slider fixo em 12,0, tempo convectivo e
astronomia dois-sois, 1 s real entre pedidos: quatro ceus com
o mesmo hash e DONE em 3,6 ms de cache, composto idem. Causa:
cada pedido chamava atualizar com a hora do slider, resetando
a hora simulada, e nunca avancava pelo tempo real decorrido;
o tempo atmosferico era recriado a cada pedido com reiniciar
quando o dt manual era zero, zerando cobertura e vento
acumulado; a astronomia era recriada a cada pedido, perdendo
t e fase acumulados; e o timer da interface so pedia de novo
nas camadas de agua, entao a camada ceu nem recebia pedido
continuo.

Correcao: o relogio mora no servidor e persiste entre pedidos.
Cada pedido avanca pelo tempo real desde o anterior, em lote,
com a velocidade e a pausa que valiam no intervalo, entao
despausar nao salta o tempo pausado e mudar a velocidade nao
vale retroativamente. A hora do pedido e a do slider e so vira
salto manual quando o valor muda, com fase e t da astronomia
acompanhando o delta e tempo atmosferico avancando o delta
para a frente, sem rebobinar em salto para tras. Passo manual
e dt atmosferico manual valem uma vez por mudanca de valor,
nao a cada pedido repetido do timer; para repetir, mude o
valor. Base de tempo atmosferico e de astronomia igual a do
pedido anterior nao recria estado; parametro novo no mesmo
preset preserva cobertura e vento, preset novo reinicia o
tempo atmosferico, declarado, e base nova de astronomia
reaplica o acumulado do relogio. O tempo atmosferico pendente
aplica uma unica vez na geracao de ceu e o pedido segue com dt
zero, com o estado acumulado na chave de cache da Ishtar em
balde de 60 s simulados, sol em balde de 0,25 grau e teto de
128 texturas no mecanismo. O timer da interface pede preview
em qualquer camada com o relogio andando, pedido durante outro
vira pendente e so o ultimo vale, sem travar a janela. O DONE
passou a levar hora simulada e tempo simulado, e a barra de
status mostra a hora simulada andando, nao o slider fixo. No
3D, o tempo real enquanto o ceu regenera em segundo plano
acumula e avanca em lote na volta, teclas do relogio nesse
intervalo viram acao pendente e o balde de regeneracao do ceu
e 600 s simulados ou meio segundo real de relogio, o maior.

Verificacao headless com a mesma sequencia da reproducao:
ceu as 12,00, depois 4,43, 6,34 e 22,76 com hashes distintos e
tempo simulado 0, 231943, 584422 e 729947 s; composto andando
e escurecendo; pausa com passo de 600 s repetido tres vezes
aplicando uma so, hash e hora parados nos pedidos seguintes;
slider manual para 18,0 valendo na hora e ficando; sem
astronomia a 3600, hora 18,00 para 19,27 e 19,97. Amostras de
ceu e composto olhadas em tempos diferentes, nuvem deslocada,
noite com estrelas e galaxia, composto escurecendo. Smoke do
EET e da Ishtar e compilacao Java na verificacao da entrega.
Janela nao aberta aqui, sem display; o tempo de geracao do
ceu com tempo atmosferico e dois sois variou de 0,2 a 3,1 s
por pedido nesta VM, assincrono na interface, entao a 86400 o
quadro pula horas ou dias simulados entre pedidos, que e a
velocidade pedida, sem travar a janela.

## Relogio do simulador no 3D 0.12.3

Bug relatado por Mateus em 2026-12-29: na imagem 2D de preview
as nuvens mudavam, no 3D nao. Causa medida: o panorama do 3D
era sempre 1024x512, geracao de 4,7 a 5,6 s nesta VM, com o
servidor preso na thread do ceu e o relogio congelado durante
a geracao, avancando em lote na volta. A 86400 um segundo real
e um dia simulado, entao cada troca voltava quase a mesma
hora e a mesma nuvem, congelamento estroboscopico. Os sois da
agua e a cor e sombra do terreno tambem seguiam do preparo
inicial, sem acompanhar a troca.

Correcao: trabalhador permanente do relogio 3D. O servidor
mora nele, o estado atmosferico persiste no processo, a
janela manda dt simulado em lote a cada 50 ms e recebe trocas
atomicas prontas, panorama, sois e terreno do mesmo instante
simulado, sem gerar nada no quadro. Panorama adaptativo pela
velocidade, declarado: ate 600 e 1024x512 cheio, ate 3600 e
512x256, ate 21600 e 384x192, acima e 256x128. Pausar ou dar
passo forca o panorama cheio de volta. Terreno e sombra
acompanham em lado adaptativo, 512, 384 ou 256, com troca na
janela limitada a uma por segundo real porque o set_world
dela limpa o cache de chunks, que voltam pelo orcamento de
24 por quadro. Sois da agua atualizam a cada troca, Esol e
brilho junto. Erro ou panico de geracao e contido e o balde
anda, sem laco apertado nem canal morto em silencio.

Verificacao headless do caminho do jogar3d no smoke,
simulacao com quadros de 20 ms a 86400 por 3 s reais, tempo
convectivo: trocas frequentes com hashes e horas distintos,
panorama 256x128 e terreno junto, numeros na linha do smoke.
Janela e quadro 3D visual nao verificados aqui, sem display
nem GPU nesta VM, prova visual e na maquina de Mateus.

## Ceu dinamico em HD 0.12.4

Mateus testou a 0.12.3 e relatou em 2026-12-29: a agua se
mexe rapido, o ceu da umas mudadas do nada, nao e dinamico e
a qualidade baixa mata. Panorama adaptativo saiu. Qualidade
minima declarada em qualquer velocidade, pausado ou a 86400:
panorama sempre 1024x512, HD, com cadeia de mipmaps e
anisotropia 8, sem cintilar ao longe.

Dinamico de verdade: dois panoramas HD na GPU misturados
suave no shader ao longo de 2,5 s reais, smoothstep com
derivada zero nas pontas, sem salto seco entre geracoes.
Entre uma geracao e outra, veu de nuvem animado por quadro
no shader, fbm derivando pelo vento, alfa baixo e cor forte
branca e azul viva por cima das cores fortes do panorama.
Geracao continua no trabalhador em segundo plano, no maximo
uma comecando a cada 2 s reais, custo amortizado fora do
quadro. Por quadro o passe de ceu amostra duas texturas em
vez de uma e avalia o veu, custo so de GPU.

Medido nesta VM: panorama 256x128 antigo gerava em 294 ms e
trocava seco, panorama HD 1024x512 gera em 4566 ms no
trabalhador. Smoke headless a 86400 por 16 s reais, tempo
convectivo: 3 trocas HD, 3 hashes, 3 horas, geracao de 862
a 4923 ms com cache, troca seca de 19,53 por canal contra
passo maximo de transicao de 2,93 por canal em passos de
0,25 s. Smoke inteiro com 67 checagens passou, WGSL validado
com naga. Quadro visual nao verificado aqui, sem display nem
GPU nesta VM: prova e na maquina de Mateus, acelerar e ver
o ceu morfar continuo em HD, pausado sempre HD cheio.

## Texturas aplicadas e nucleos por fracao 0.13.0

Pedido de Mateus em 2026-12-29: texturas na Ishtar aplicadas
no EET e opcao de escolher quantos nucleos do processador
usar, por fracao, para ver o minimo do minimo.

Textura: terreno 2D e 3D consome o material da Ishtar 0.12.0
por coordenadas do mundo, grama, terra, areia, pedra, rocha
e neve com mistura suave e LOD de longe. Arvore no mapa 2D e
copa texturizada com tronco curto. No 3D a cor do terreno por
vertice ja vem texturizada da Ishtar e o shader de terreno da
Haruna soma o ruido dela. Arvore no 3D ganhou passe proprio na 0.14.0, ver secao
seguinte, sem tocar o Enki.

Nucleos: interface com combo editavel em Desempenho, `1/8`,
`1/4`, `1/2`, `3/4`, `todos` ou numero absoluto, persistido em
`eet.properties`, e CLI `--nucleos` em render, preview-server,
shot3d, jogar3d, stream e smoke. Fracao arredonda para cima
com minimo 1. No Linux o processo reexecuta sob `taskset` com
afinidade, limitando geracao, preview, ceu, sombra, fluxo,
scatter do Enki e threads Rust. OpenMP do Fortran e variaveis
de pool valem em qualquer plataforma. GPU e processo externo
ja aberto ficam fora do limite, declarado na interface e no
log. Trocar a fracao reinicia o preview persistente.

Minimo do minimo medido nesta VM de 4 nucleos, AMD EPYC
compartilhado, tempos de parede com ruido de vizinho e
processador de Mateus cerca do dobro em single-core:

| cenario | 1/8, 1 nucleo | 1/4, 1 nucleo | 1/2, 2 nucleos | todos, 4 |
| --- | ---: | ---: | ---: | ---: |
| composto grade 768 lado 512 | 1011 ms | 956 ms | 810 ms | 1157 ms |
| ceu grade 384 lado 512 | 2906 ms | nao medido | 2836 ms | 2626 ms |
| regiao 1024 do mundo 8100 streaming | 4655 ms | nao medido | 2229 ms | 3666 ms |

Memoria: composto pequeno pico perto de 90 MiB, regiao do
mundo grande pico 99 a 101 MiB com cache de 61,5 MiB de teto
256 MiB, abertura do mundo 8100 so pelo cabecalho. Um nucleo
so roda tudo, mais lento no ceu e na regiao grande. Todos
nem sempre ganha nesta VM compartilhada, contencao medida e
declarada, nao promessa de escala. Quadro 3D visual nao
verificado aqui, sem display nem GPU: prova na maquina de
Mateus, trocar a fracao e jogar.

## Arvore 3D com material, agua integrada e nevoa 0.14.0

Foto de Mateus em 2026-12-29: arvore 3D inteira verde
chapada, tronco sem textura, onda saindo da agua como lamina
branca solta e primeiro plano estourando branco. Nevoa estava
certinha, so um pouco rala.

Arvore: passe proprio instanciado do EET, sem tocar o Enki.
Scatter, especie, posicao e altura continuam dela; arvore nao
vai mais para o `set_props` dela. Tronco afunilado com galhos
e casca da Ishtar com normal, copa em aglomerados de icosaedro
com material copa e folha em duas escalas, tinta forte por
especie, outono laranja, pinheiro verde escuro, betula de
tronco claro, salgueiro pendente, palmeira em leque. Variacao
por instancia com hash inteiro, LOD perto forma inteira, meio
tres aglomerados, longe um. Tetos de 12000 troncos e 26000
aglomerados por janela, mais perto primeiro, geracao de
instancias medida em 1,2 ms no smoke. Sombra do terreno
amostrada do mapa da Ishtar, luz somada por sol e vento leve
na copa.

Agua: onda integrada a superficie, altura limitada pela
profundidade local, deslocamento horizontal curto, margem
rasa sem levantar folha. Espuma dentro da superficie e
sumindo com a distancia, transparencia por profundidade,
angulo e distancia, brilho com teto e ombro de exposicao
para o primeiro plano nao estourar branco. Lamina de queda
com alfa baixo e borda comida pelo ruido, dissolvendo na
nuvem do pe.

Nevoa: densidade de 0,00016 para 0,00022, um pouco mais
densa, fase Henyey-Greenstein com g igual a 0,55 e teto de
cor, acende olhando para o sol sem lavar a cena de branco.

Smoke com 75 checagens passou, WGSL de arvore, agua, queda e
ceu validado com naga. Quadro visual nao verificado aqui, sem
display nem GPU nesta VM: prova e a foto de Mateus na maquina
dele, arvore de perto, margem da agua e vista longe.


## Textura no modelo dela, queda dissolvida e nevoa 0.15.0

Correcao de Mateus em 2026-12-29: o modelo 3D da Haruna ja
vem com folha, o pedido era so textura. A copa em bola de
aglomerado da 0.14.0 foi revertida inteira, sem geometria
nova, sem teto novo e sem LOD nosso. A arvore desenhada e o
modelo dela, mesma chamada do `set_props` dela, mesma
variante pela rotacao, idade, semente e escala: madeira e
folhinha assada na malha separadas pelo marcador `wood`
dela, tufos de folha instanciados com as matrizes dela.
Madeira recebe casca da Ishtar com normal, folhinha e tufo
recebem folha com alfa e copa em escala de metros do modelo,
tinta forte por especie e variacao por instancia. O passe
existe so porque o render dela nao expoe textura externa de
prop; a geometria nao muda uma virgula. Smoke confere o
modelo identico em duas geracoes: CommonTree variante 1 com
4432 triangulos de madeira, 2510 de folhinha, 108 tufos de
86 triangulos, 19,0 m. Instancias da janela, 13460 arvores
em 16 modelos, geracao em 0,7 ms a 1/8 de nucleo.

Queda: retangulo branco repetido morreu. Lamina com borda
dissolvida em faixa larga comida por duas escalas de ruido,
alfa comido pela mascara do corpo e teto de 0,27, cor menos
branca. Goticula e nuvem do pe com janela radial que zera
antes da borda do quad em qualquer direcao, erosao por ruido
e alfa menor, descarte abaixo do limiar.

Nevoa na densidade exata pedida por Mateus: 0,01863 por
metro, distancia em metros na formula 1 menos exp de menos
(d vezes densidade) elevado a 1,7. Vale 5,6 por cento a
10 m, 58,8 por cento a 50 m e 94,4 por cento a 100 m, com
teto de mistura 0,92 e cor com teto 0,85 para nao lavar.
Vale nos passes da Ishtar, arvore, agua e queda. O terreno
do render dela segue com a nevoa dela, sem gancho externo.

Smoke com 76 checagens passou a 1/8 de nucleo. Quadro
visual nao verificado aqui, sem display nem GPU nesta VM:
prova e a foto de Mateus, arvore de perto, queda e vista
com nevoa.

## Cidade do Marduk sobre o mundo 0.16.0

O Marduk Open Structures Generator gera a cidade fora daqui e
entrega OBJ, MTL, binario e manifesto na pasta `saida/` dele.
O EET le e mostra, sem gerar geometria e sem tocar o Enki:
`--cidade caminho/cidade.obj` ou `--marduk pasta` no `shot3d`
e no `jogar3d`, aceitando a pasta do gerador, a pasta `saida`
ou o OBJ direto. Na interface Java, secao Cidade do Marduk com
caminho persistido em `eet.properties`, vazio desliga, e o
botao Jogar 3D passa `--marduk` quando preenchido.

Leitor em `src/marduk.rs`, validado: vertice e normal finitos,
indice positivo ou negativo dentro da faixa, poligono em
leque, erro limpo com linha, normal ausente sai da face e e
contada. Manifesto ao lado e conferido contra a malha,
triangulos exatos, vertices como teto porque a malha final
separa vertice por normal, objetos, casas, transposicao e
conectividade impressos no console. Cidade de verdade lida
em 2026-12-29, semente 7: 191058 vertices separados por
normal de 121761 do manifesto, 63686 triangulos conferindo,
LOD1 com 41582 conferindo, 13 materiais, 256x25x256 m,
degenerados 0, sem normal 0, maior transposicao 0 m2 e 198
de 198 conectados pelo manifesto.

Transposicao: centro da cidade no spawn dela, terra seca
perto do centro pelo `find_spawn` do Enki, porque o centro
geometrico pode ser fundo do mar. Base local assentada no
chao do spawn menos meio metro, para a saia de terreno da
cidade cruzar o terreno dela sem flutuar na borda. Na fixture
sintetica seed 7 o spawn caiu em (6564, 6000), chao 35,4 m.

Passe proprio `src/cidade_marduk.wgsl`, depois do render dela
e das arvores, antes do ceu e da agua, nos dois caminhos,
`shot3d` e `jogar3d`, com relogio do simulador atualizando
os sois igual aos outros passes. Material do MTL vira textura
procedural existente da Ishtar por nome, em array de texturas
com cor e normal e mipmaps: parede e pedra, pedra e vao
escuro e rocha, tijolo, telhado e tecido e terra, madeira e
tronco, areia e areia, grama e grama, folha e folha, azul
lapis e ouro e pedra com tinta forte. A cor Kd do MTL e a
tinta sobre a textura, UV pela face dominante da normal em
metros do mundo, sem UV no OBJ. Nome desconhecido cai em
pedra com a tinta dele, contado no resumo. Luz somada por
sol com especular pelo brilho do material, ouro e agua
brilham, sombra do terreno por celula e nevoa 0,01863 com
fase Henyey-Greenstein, igual as arvores.

LOD simples por distancia ao centro da cidade: perto LOD0,
alem de 700 m LOD1 quando o pacote traz, troca contada no
console. Sem cidade pedida o passe nem nasce e o voo segue
como antes, 1 nucleo incluido. O `shot3d` com cidade grava
tambem `3d-marduk-cidade.png`, camera a cerca de 260 m do
centro, LOD0.

Smoke ganhou 5 checagens da cidade sobre fixture sintetica
declarada, leitor, materiais, transposicao, manifesto, LOD e
erro limpo, 81 checagens no total passando a 1 nucleo. WGSL
validado com naga fora da GPU. Quadro visual nao verificado
aqui: esta VM nao tem adapter de GPU nesta sessao, o
`shot3d` com a cidade real leu, conferiu e transpos, e parou
no adapter igual ao caminho sem cidade. Prova e a foto de
Mateus com `--marduk` no `jogar3d`, cidade de perto e de
longe para ver a troca de LOD.

## Correcao wgpu 0.16.1

Especie de arvore sem tufo gerava o buffer `mats_tufo` com
4 bytes. O shader declara `array<mat4x4<f32>>` no group 1
binding 1 e a validacao do wgpu exige um elemento de 64
bytes mesmo no desenho da malha, derrubando o 3D. Agora
lista vazia aloca um elemento do layout, matriz identidade
de reserva para tufo, instancia vazia com 64 bytes, vertice
e indice vazios pelo stride, e todo uniform dos passes de
arvore, cidade, ceu, agua e queda declara
`min_binding_size` igual ao tamanho do struct WGSL. Smoke
confere todas as especies e variantes de arvore, contando
as sem tufo, e os tamanhos minimos. Quadro visual nao
verificado nesta VM sem GPU, prova e o jogar3d de Mateus.

## Licenca

AGPL v3, como o Enki, o Temenanki e a Ishtar. Ver `LICENSE`.


## Desempenho de arvore 0.16.2

Relato de Mateus em 2026-12-29: FPS caindo, suspeita nas
arvores, movimento de folha dispensavel. Medido: modelo comum
dela tem 6942 triangulos de malha e 108 tufos de 86, total
16230 por arvore, com descarte por alfa e ate 32 submissoes
por quadro, uma por modelo e modo.

Correcao: movimento de folha removido, LOD por distancia com
tufo so ate 260 m, malha dela com folhinha assada ate 800 m,
amostra deterministica ate 1800 m e vista alta amostrada,
textura de folha e normal so ate 240 m sem descarte longe,
anisotropia 2 e um passe por modo. Janela tipica de voo no
smoke: 382 arvores e 4465508 triangulos sem LOD, 168 arvores
e 995490 triangulos com LOD, corte de 78 por cento. FPS real
so na maquina dele.

## Nevoa unica e arvore sem branco 0.16.3

Foto de Mateus em 2026-12-29, FPS liso e arvore branca
lavada com grama saturada ao lado. Causa medida: terreno da
Haruna usa densidade de nevoa 1,6 dividido pela distancia de
vista, 0,000178 por metro andando com vista de 9000 m, cor
0,58, 0,65, 0,74. Os passes do EET usavam 0,01863 por metro,
cerca de cem vezes mais: 59 por cento de nevoa a 50 m e 94
por cento a 100 m na arvore, cidade, agua e queda, enquanto
terreno quase nao tinha nevoa na mesma distancia.

Correcao: uma nevoa so na cena. Arvore, cidade, agua e queda
recebem por uniform a densidade do terreno dela para a vista
atual, andando ou voando, e a mesma cor base, com fase
Henyey-Greenstein contida por cima. Com vista de 9000 m vale
0,03 por cento a 50 m, 1,6 por cento a 500 m e 89 por cento
a 9000 m. Tinta da especie mais presente no albedo, ambiente
azul e translucidez da folha contidos, sombra interna mais
funda: cor forte sem branco lavado. Amostra da curva em
`amostras/nevoa-arvore-antes-depois.png`.

Smoke com 83 checagens passou, incluindo densidade, cor e
uniform nos quatro passes. Quadro visual nao verificado
aqui, sem GPU nesta VM: prova e a foto de Mateus no mesmo
lugar.

## Cidade gerada para o mundo 0.16.4

Relato de Mateus em 2026-12-29: a cidade tinha que ser gerada
para o `enki.bin` selecionado, nao uma cidade generica jogada
sobre qualquer mundo. Contrato com o Marduk: gerada com
`--bin`, a cidade sai em coordenadas do mundo Enki, x e z em
metros de 0 ate o lado do mundo e y absoluto, assentada no
terreno real daquele mundo. O `manifesto.json` declara
`coordenadas` igual a `mundo_enki`, `centro_mundo_x`,
`centro_mundo_z`, `cota_base_m`, `mundo_arquivo`,
`mundo_chave`, `mundo_grade`, `mundo_m` e `mar_m`. Sem
`--bin`, coordenadas locais como antes.

No EET, `src/marduk.rs` le os campos novos, a chave u64 exata
do texto sem passar por float, e o pacote expoe se esta em
coordenadas do mundo. Em `src/render3d.rs`, cidade
`mundo_enki` entra com deslocamento zero, log com centro e
cota, e conferencia de centro dentro do mundo carregado e de
chave, grade, lado e mar compativeis com o mundo atual.
Cidade gerada para outro mundo nao e recusada em silencio nem
fingida assentada: aviso forte no log nomeando cada
divergencia, ela entra nas coordenadas gravadas e o conserto
declarado e gerar de novo com o `--bin` deste mundo. Campo
ausente do manifesto tambem avisa forte, conferencia
incompleta. Cidade generica local segue intacta: centro no
spawn dela, chao dele menos meio metro.

Na interface Java, a nota da secao Cidade do Marduk diz os
dois modos, cidade gerada para este mundo entra assentada e
generica vai para o spawn, sem mudar a persistencia do
caminho em `eet.properties`.

Smoke com 88 checagens passou, 5 novas sobre fixture
sintetica declarada em coordenadas `mundo_enki`, centro
(4321, 7654) e cota 87,5 m: deteccao e campos do manifesto
com chave acima do i64 lida exata, deslocamento zero com a
malha ficando nas coordenadas gravadas, aviso forte de outro
mundo e caminho local intacto. Quadro 3D visual nao
verificado aqui, sem GPU nesta VM: prova e a foto de Mateus
com cidade gerada pelo `--bin` do mundo aberto, assentada no
terreno, e a generica no spawn.

## Integracao Marduk x EET conferida

Correcao da conferencia de integracao: o Marduk emite
`mundo_chave` como texto hexadecimal de 16 digitos, seguro em
JSON acima do i64, e o leitor do manifesto no EET so aceitava
numero decimal, devolvendo campo ausente e aviso forte falso.
Agora `u64_manifesto` le texto hex, com ou sem prefixo `0x`, e
numero decimal de manifesto antigo, sempre exato sem float.
A fixture sintetica do smoke passou a trazer a chave em hex
acima do i64 e uma checagem nova trava os dois formatos
lendo o mesmo u64.

Abrir no EET tambem fechou: a interface Java aceita
`--marduk caminho` e `--cidade caminho` na linha de comando,
preenchendo o campo Cidade do Marduk com persistencia normal
em `eet.properties` ao fechar. Antes o caminho da cidade
caia no ramo de argumento solto e sobrescrevia o binario do
eet. O template padrao do Marduk virou
`./run.sh {mundo} --marduk {cidade}` e o `run.sh` daqui ja
repassava os argumentos.

Prova ponta a ponta headless, checagem temporaria fora do
repo usando a biblioteca do EET: fixture do Enki gerada pelo
binario release do Marduk, grade 513 e lado 4096 m, cidade
costeira semente 7 gerada com `--bin` nela, centro
(1352, 536), cota base 20,06 m, 56446 triangulos e LOD1 com
41562. O pacote carregado no EET declarou
`coordenadas_mundo_enki` verdadeiro, chave hex do manifesto
`a291c10b4f6feda1` igual a chave do cabecalho do `.bin`,
acima do i64, assentamento com deslocamento zero e sem
aviso. Smoke com 89 checagens passou, `javac` da interface
passou e o modo headless com `--marduk` e com `--cidade`
renderizou o preview sem trocar o binario. Quadro 3D visual
segue nao verificado aqui, sem GPU nesta VM: prova e a foto
de Mateus abrindo pelo botao do Marduk.

## Varios assentamentos e cidade achavel 0.16.5

Relato de Mateus em 2026-12-29: selecionou o `cidade.bin` no
EET e nao achou a cidade do Marduk no 3D. Duas causas juntas,
o `carregar_pacote` so aceitava OBJ e pasta e a camera inicial
nascia na visao geral de um mundo de 12 km. Agora o caminho
aceita pasta do gerador, pasta `saida`, `cidade.obj`,
`cidade-lod1.obj` resolvendo o OBJ irmao, `cidade.bin`
resolvendo o `cidade.obj` ao lado e `manifesto.json`
resolvendo o OBJ ao lado, com a resolucao declarada na
conferencia e erro claro nomeando o que foi tentado quando
nao acha. Na interface Java o seletor da cidade filtra pasta,
`.obj`, `.bin` e `.json`, e o rotulo diz os quatro.

Contrato novo do Marduk, varios assentamentos num pacote so:
grupos `o assentamento_<i>_<tipo>` no `cidade.obj` e no
`cidade-lod1.obj`, mesma ordem nos dois LODs, e o manifesto
traz `assentamentos` com nome, tipo, terreno, centro, cota
base, raio, objetos e casas de cada um, capital primeiro e
centro do mundo igual ao da capital. O leitor guarda o grupo
de cada triangulo, le a lista sem dependencia nova, com os
campos escalares lidos fora do array para objetos e casas da
lista nao passarem pelos totais, e confere a contagem contra
os grupos nomeados da malha. Sem lista no manifesto, os
assentamentos saem da caixa de cada grupo; sem grupo nomeado,
um assentamento so com a caixa da cidade inteira, formato
antigo intacto.

Desenho por grupo: preparo de GPU em faixas de indices por
grupo, centro e raio da caixa de cada um, e decisao pura por
assentamento. Perto LOD0, alem de 700 m da borda do grupo
LOD1 quando existe, alem de 2500 m da borda ou do far do
quadro o grupo nao desenha ate o teleporte chegar perto.
Faixa do LOD1 casada pelo nome do grupo e, sem nome igual,
pela ordem; sem faixa correspondente o grupo desenha no
LOD0, nunca some por divergencia entre LODs. Sem grupos
nomeados o comportamento e o antigo, LOD pela distancia ao
centro e desenho inteiro, sem corte. O log conta grupos em
LOD0, LOD1 e cortados quando o resumo muda.

Spawn garantido visivel: com cidade, a camera inicial do
`jogar3d` nasce perto da capital, primeiro assentamento,
olhando para o centro dela em altura segura sobre terreno e
cota, e o `shot3d` de perto usa a mesma camera. O log lista
os assentamentos numerados com tipo, coordenadas, cota, raio
e distancia do spawn e da camera. Teleporte na janela: tecla
T cicla os assentamentos, teclas 1..9 vao direto, camera vai
para perto olhando o centro, nome e coordenadas no log e no
titulo da janela, sem HUD novo. Alvo do teleporte, ciclo e
digito sao funcoes puras conferidas no smoke.

Smoke com 95 checagens passou, 6 novas sobre fixture sintetica
declarada de tres assentamentos carregada pelo `cidade.bin`:
grupos na mesma ordem nos dois LODs, manifesto capital
primeiro, todos os caminhos aceitos e erro claro sem OBJ,
faixas de GPU por grupo, culling e LOD em funcao pura, alvo
de teleporte e fallbacks de caixa. `javac` da interface
passou. Quadro GPU nao verificavel nesta VM, sem display nem
adapter: prova e Mateus abrir o `jogar3d` com a cidade de
varios assentamentos, camera ja na capital, T e 1..9
passeando entre eles.

## Minimapa, bussola e fluxo de um clique 0.17.0

Pedido de Mateus em 2026-12-29: colocar cidade estava infernal
e o 3D precisava de modulo inferior com minimapa e bussola
mostrando direcao das estruturas com etiqueta. Achado no
fluxo: o `comandoJogar3d` da interface nem passava `--marduk`,
entao cidade escolhida no campo nao entrava no Jogar 3D.

Fluxo de um clique na interface e na toolbar: botao Gerar
cidades e jogar, estilo selecionavel entre mesopotamico, vila,
deserto e costeiro. O EET acha o Marduk ao lado, por
`MARDUK_HOME` ou pelo caminho da cidade, gera assentamentos
para o mundo `.bin` selecionado com a semente e os nucleos da
interface em `cache/marduk/<mundo>-seed<seed>-<estilo>`,
preenche o campo da cidade sozinho, persiste e abre o Jogar
3D em seguida. Sem mundo selecionado ou sem Marduk ao lado, o
erro diz o que falta no log.

Modulo `src/minimapa.rs` com passe `src/minimapa.wgsl`: area
inferior da janela do `jogar3d` com minimapa do terreno
amostrado da cor do mundo, agua azul, assentamentos com
marcador por tipo e etiqueta numerada, jogador como seta na
direcao do rumo e norte marcado. Ao lado, bussola de cento e
oitenta graus centrada no rumo atual, cardeais N, NE, L, SE,
S, SO, O e NO, marcadores numerados na direcao certa, seta na
borda para estrutura fora da faixa e etiquetas das seis mais
proximas com tipo, distancia e rumo. Norte e menos z, leste e
mais x. Clique num assentamento do minimapa teleporta para
perto dele olhando o centro, sem capturar o mouse; clique
fora continua capturando. T e 1..9 seguem valendo. Raster CPU
1400x260 no maximo a cada 100 ms, textura so sobe quando muda,
quad sem profundidade por cima do 3D.

Smoke com 96 checagens passou, nova sobre rumo cardinal,
ordem por distancia, clique no marcador, clique fora sem
teleporte e raster com screenshot headless olhada em
`amostras/minimapa-bussola.png`. `javac` da interface passou.
Quadro 3D visual nao verificado nesta VM sem GPU: prova e a
foto de Mateus com o overlay na area inferior e o clique
teleportando.


## Cidade assentada e HUD compacto 0.17.1

Foto de Mateus em 2026-12-29 mostrou assentamentos como ilhas
flutuando no ceu cinza, bussola gigante e minimapa embaixo.
Causa medida no codigo: mundo grande entra em streaming sobre
regiao extraida de 1536 celulas centrada no meio do mundo, em
coordenada local, mas a cidade do Marduk entrava em coordenada
global do mundo inteiro e a camera teleportava para a capital
fora do terreno carregado. Sem terreno embaixo, plataforma da
cidade virava ilha e o fundo era o horizonte cinza.

Correcao: `Mundo` carrega origem da janela, lado total e grade
total. Com cidade e sem centro pedido, a regiao nasce centrada
no assentamento inicial. Cidade global converte pela origem
para a cena local, camera converte igual, grupo fora da janela
de terreno nao desenha flutuando e teleporte para assentamento
fora dela reinicia o `jogar3d` centrado nele com
`--centro-x-m`, `--centro-z-m` e `--assentamento`, recarregando
o terreno dele. Minimapa usa amostra do mundo inteiro mesmo
com 3D sobre regiao. Ceu ganha saturacao forte declarada e
horizonte azul viva no passe, sem inventar fenomeno.

HUD refeito em dois overlays separados: minimapa quadrado de
240 px no canto superior esquerdo com textura interna 720x720,
bussola compacta de 560x72 na parte inferior central com
textura interna 1680x216, densidade tripla, etiquetas com
fundo e texto nitido. Clique no minimapa segue teleportando.

Smoke com 97 checagens passou, com cidade global convertida
para janela de origem deslocada, grupo fora da janela cortado
e screenshots headless do HUD olhadas em `amostras/minimapa.png`
e `amostras/bussola.png`. Janela
e quadro 3D visual nao verificados aqui, sem display nem GPU:
prova e a foto de Mateus no mesmo mundo, cidade assentada no
terreno, minimapa em cima e bussola pequena embaixo.

## Escala, corrego e disco verde 0.17.2

Cidade do Marduk em escala humana, assentamento perto de agua com
corrego ligado a fonte do Enki e sem disco de grama sobre o terreno.
Passe da cidade com vies de profundidade para rua, praca e cais nao
brigarem com o terreno de longe.

## Escala proporcional e chao sem branco 0.17.4

Cidade do Marduk com fator proporcional unico de 1,25 em pegada,
quadra, rua, praca e estruturas, porta humana de 2,4 m para olho a
1,75 m. Material rua do Marduk mapeia para terra da Ishtar. Passe da
cidade com albedo limitado, luz difusa contida e ombro de exposicao:
rua, praca e cais leem terra e pedra, sem branco estourado.

## Fundo sob o detalhe 0.17.5

Fotos de Mateus em 2026-12-29: numa, terreno detalhado devia
estar sobre o placeholder em grade; na outra, faltava terreno
onde devia ter. Causa: Renderer da Haruna limita o far a vista
vezes 1,25 mais 500, mas passes do EET usavam far maior, com
profundidade incomparavel entre detalhe e fundo amostrado.
Fundo tambem podia nascer deslocado se a amostra nao fosse o
mundo inteiro, como no shot3d em streaming sem amostra.

Correcao: far unico calculado com o mesmo teto para terreno,
fundo, arvores, cidade e agua. Fundo so nasce de amostra do
mundo inteiro, vertice global convertido pela origem da regiao,
fora da mascara vira mar no nivel dela e vies positivo de
profundidade mantem fundo atras do detalhe. Shot3d em streaming
carrega amostra do mundo inteiro e desenha fundo na mesma ordem
do jogar3d. Smoke com 98 checagens passou, nova de far, amostra
e origem. Quadro visual nao verificado nesta VM sem GPU, shot3d
parou em sem adapter: prova e foto de Mateus no mesmo lugar.

## Mundo encaixado sem branco 0.17.6

Foto de Mateus em 2026-12-29: parte fora do lugar com branco
esquisito, mundo desencaixado de onde devia estar. Causas
medidas no codigo: fundo amostrado sem conversao sRGB nem
luz do terreno dela lavava branco, triangulo fora da mascara
virava plano quadrado do tamanho do mundo e, na regiao
extraida, quad fora da mascara nao desenhava mas a saia de
todo chunk desenhava, grade sem chao embaixo.

Correcao: fundo com normal por gradiente, mesma luz e mesma
conversao sRGB do terrain.wgsl dela, terra so com os quatro
cantos dentro da mascara e plano de mar largo centrado no
mundo fechando o horizonte sem borda quadrada. Na regiao
extraida, fora da mascara vira fundo de mar plano so no mundo
entregue ao render, mascara real intacta para scatter, agua
da Ishtar e cidade. Smoke com 99 checagens passou, nova de
pontos conhecidos: canto global vira local pela origem,
bordas leste e sul exatas e mar largo na cota certa. Quadro
visual nao verificado nesta VM sem GPU: prova e foto de
Mateus no mesmo lugar.

## Fundo com cor e sol do detalhe 0.17.7

Foto de Mateus em 2026-12-29: mesma divisao diagonal, agora
escura. Causa raiz medida no codigo: o detalhe e iluminado
pelo SUN fixo do Renderer dela e pintado com a textura de
terreno da Ishtar, enquanto o fundo usava sol da hora, baixo,
e cor crua do Enki. Dois insumos diferentes, dois terrenos
visiveis com fronteira reta na borda da regiao.

Correcao: fundo recebe a mesma textura Ishtar sobre a amostra
do mundo inteiro, mesmo SUN fixo dela, mesmo detalhe
procedural do terrain.wgsl no shader e meio metro abaixo em
vez de tres, sem degrau na borda. Smoke com 100 checagens
passou, nova provando textura identica celula a celula entre
fundo e detalhe e sol do fundo igual ao SUN dela. Quadro
visual nao verificado nesta VM sem GPU: prova e foto de
Mateus no mesmo lugar.

## Streaming continuo na caminhada 0.17.8

Mateus em 2026-12-29: a parte escura nao podia ficar em modo
caminhada, parecia fora do mundo. Causa: em mundo grande o
Jogar 3D extraia uma regiao detalhada fixa de 1536 celulas e a
caminhada vivia presa nela, com o fundo amostrado do mundo
inteiro desenhado alem da borda. Andando ate a borda, o chao
detalhado acabava e o fundo virava o chao, fora do mundo.

Correcao: a regiao detalhada acompanha o jogador. Ao entrar
na margem de 30 por cento da regiao, a proxima regiao e
extraida do arquivo e preparada em segundo plano, com
antecipacao pela velocidade, e a troca acontece atomica entre
quadros preservando olho global, rumo, modo, relogio, ceu,
tempo atmosferico, astronomia e cidade. Caminhando, o chao
vem sempre do terreno detalhado: a margem interna segura o
player a 24 m da borda enquanto a regiao seguinte prepara e
a borda verdadeira do mundo segura a 2 m. O fundo amostrado
fica so alem do detalhe, no horizonte, com a mesma textura e
sol da 0.17.7. Voando para longe, a regiao tambem segue e a
colisao ao pousar usa o chao detalhado da regiao nova, com a
amostra do mundo inteiro so como aproximacao enquanto a
troca prepara. Cidade do Marduk em coordenadas do mundo
converte pela origem nova, cidade generica fica onde estava.

Smoke com 101 checagens passou, nova de streaming continuo:
sem troca no meio da regiao, troca quantizada na margem,
sem troca inutil na borda do mundo, limites de caminhada de
24 m na borda interna e 2 m na borda do mundo e caminhada
simulada ate a borda leste com recentragens sem o olho local
passar da margem de chao detalhado. Quadro visual nao
verificado nesta VM sem GPU: prova e Mateus andar ate a
antiga borda no mesmo mundo e mandar foto, sem parte escura
fora do mundo e sem cair do chao.

## Horizonte de mar liso fora da mascara 0.17.9

Mateus em 2026-12-29: fora do mundo, onde devia ser vazio,
havia um plano azul com listras na paleta, como textura de
agua esticada. Causa dupla: a agua detalhada lia a mascara
cheia do mundo entregue ao render, preenchida fora da
mascara real so para a saia de chunk nao desenhar solta, e
o plano largo de mar do fundo recebia o ruido procedural do
terreno no shader, que em angulo rasante vira listra.

Correcao: a mascara real fica guardada no preparo e na
janela, atravessando a troca de regiao do streaming, e a
agua detalhada so nasce com os quatro cantos dentro dela.
O fundo ganha marca de mar por vertice: mar e horizonte
liso, sem ruido, sem detalhe e sem brilho, gradiente so por
distancia ate o azul do ceu de horizonte. O chao fora da
mascara na regiao detalhada desce para quarenta metros
abaixo do nivel do mar, sob o plano de horizonte, na cor
da nevoa.

Smoke com 102 checagens, nova provando quad de agua dentro
da mascara aceito e quad com canto fora rejeitado, e a
checagem do fundo conferindo a marca de mar vertice a
vertice. Quadro visual nao verificado nesta VM sem GPU:
prova e foto de Mateus olhando para fora do mundo, sem
plano azul listrado.

## Vazio fora do mundo sem agua nem chao 0.17.10

Mateus em 2026-12-30: ainda havia agua fora do mundo, agora
com chao debaixo. Causa: o plano largo de mar do fundo
cobria o vazio fora da mascara e a mascara preenchida da
regiao detalhada desenhava terreno debaixo dele.

Correcao: plano largo removido, mascara real intacta no
mundo entregue ao render e altura fora da mascara descendo
so para a saia de chunk ficar abaixo do horizonte. Fora da
forma do mundo e vazio e ceu, sem agua e sem chao. Mar so
dentro da mascara, abaixo do nivel dela.

Smoke com 102 checagens, fundo com vertices so da amostra
e zero triangulo com canto fora da mascara. Quadro visual
nao verificado nesta VM sem GPU: prova e foto de Mateus
olhando para fora do mundo, horizonte limpo.

## Rede de caminhos e limpeza de arvores 0.17.11

Cidade do Marduk agora traz a rede de caminhos em raiz nos grupos
`caminho_*` dos dois LODs, com depth e pai por assentamento no
manifesto. A conferencia separa grupo de assentamento de grupo de
caminho e confere ligacoes, extras entre vilas, pontes estruturais,
depth maximo e todos ligados.

O pacote tambem le `limpeza-arvores.csv` ao lado do OBJ. No preparo
3D, arvore do scatter da Haruna dentro de circulo ou segmento de
rua, estrutura, praca, canal, muralha ou caminho e removida antes
de desenhar. Pedra, arbusto, graminea e demais props ficam. Pacote
antigo sem o CSV continua abrindo, sem zonas.

## Amostrador canonico e sag medido 0.17.12

Ideias reimplementadas do Space3d (Apache-2.0) e do Ravine
(MIT), sem codigo deles: amostrador canonico unico sobre o
`sample_at` da Haruna, sag do fundo medido pela curvatura
local em vez de meio metro fixo, detalhe derivado por hash do
scatter sem campo novo no `.bin`, agua de queda em duas
escalas e banco de prova de quadros com mediana e p99 para
camera fixa. Ceu HD segue sem degradacao silenciosa.

## Repasse de qualidade 0.17.13

Auditoria do que e nosso, Enki intocado para a Haruna: uso da
CLI listando `tempo` e `preview-server` que faltavam, clone
de `Pedido` que ja e `Copy` removido, `drop` em tipo sem
`Drop` trocado por fim de emprestimo explicito e lifetime
redundante do minimapa removido. Tentativa de trocar a
serializacao de bytes de buffer por reserva manual foi medida
e revertida: o `collect` atual foi mais rapido no microteste
de um milhao de f32 nesta VM, mediana 0,11 ms contra 0,70 ms.

## Simulacao 3D 0.17.14

Repasse da simulacao 3D, Enki intocado: rajada da agua
calculada uma vez por vertice em vez de uma por onda curta,
ceu sem escrita de profundidade e amostrando so o panorama
vigente fora da transicao, tufo ordenado pela mesma distancia
3D da contagem, janela de props renovando perto do olho para
o LOD nao ficar centrado atras, fundo sem usar o campo
`water` gabarito do Enki, agua andando em tempo real e nao
no relogio do simulador, hora que nunca volta com panorama
de snapshot antigo, caminhada em subpassos com teto de
multiplicador a pe, HUD rasterizando so quando olho, rumo ou
assentamento mudam e LOD da cidade com histerese de dez por
cento na fronteira. Limite honesto: quadro visual e tempo de
quadro na GPU seguem prova na maquina do Mateus, esta VM nao
tem GPU.

## Simulacao 3D 0.17.15

Segunda passada das auditorias: voo preso ao mundo, descarte
de regiao com cooldown, cidade generica fixa no lugar global
na troca de regiao, yaw normalizado, Shift e Ctrl direitos,
rumo da bussola nunca 360, alfa da agua subindo com a nevoa,
deslocamento Gerstner apagando com o fade e especular da
cidade so em face iluminada.

## CPU-only 0.18.0

Pedido de Mateus em 2026-12-30: compatibilidade do Asus EeePC
701 ao ThinkPad linha P recente, com SPARC-V e UltraSPARC.
Binario separado em `cpu/`, sem GPU, wgpu, winit, Fortran ou
dependencias, lendo o mundo por amostragem com seek e desenhando
em software com qualidade adaptativa. Perfis eeepc701, sparc-v8,
ultrasparc, equilibrado e thinkpad-p, automatico por arquitetura
e memoria. Reserva C99 para SPARC V8 e Solaris sem Rust. Detalhe
e limites honestos em `docs/COMPATIBILIDADE-CPU.md`. Enki
intocado.

## Frustum nos passes proprios 0.18.1

Auditoria dos passes do EET, Enki intocado: o terreno e os
props dela ja tinham frustum culling, mas arvore e cidade do
EET so cortavam por distancia e LOD. Arvore atras da camera
era submetida igual a da frente, e assentamento dentro dos
2500 m desenhava mesmo fora da vista.

Correcao: planos do frustum extraidos da mesma matriz
view-projecao que vai para a GPU, funcao pura com caixa
conservadora e margem em metros, conta nao finita nunca
apaga geometria. Arvore ganha tile espacial de 512 m, o
mesmo tamanho do tile de props dela: instancias do modelo
ficam num buffer so, cada tile e uma fatia alinhada pelo
limite do device com bind group proprio, caixa pelo raio
local exato do modelo dela vezes escala, tufo continua
prefixo dentro do tile e o shader nao muda. Cidade ganha
caixa min e max por grupo no preparo de GPU e corta grupo
fora do frustum antes da decisao de distancia e LOD, com
margem para a diferenca de caixa entre LOD0 e LOD1. Modo
tufo sem tile visivel nem abre passe.

Medido headless nesta VM, sem GPU: smoke com 106 checagens
passou, a nova prova frente fica e atras, lado, cima e alem
do far saem, anel sintetico de oito tiles de arvore a
1000 m submete 3 tiles e 30 de 80 instancias, contra 8 e 80
antes, e 20000 quadros do teste de caixa custam 1,7 ms de
CPU no total. Tres testes unitarios da matematica e do
prefixo de tufo passaram. Troca declarada: mais desenhos
pequenos por quadro, um por tile visivel e modelo, em troca
de nao submeter vertice fora da vista. Quadro visual e
tempo de GPU seguem prova na maquina de Mateus, esta VM nao
tem GPU nem display.

## Compatibilidade de clone local 0.18.2

Erro de Mateus em 2026-12-30: Enki local anterior ao
`sample_at` e ao `detail_hash` quebrava a compilacao, e o
patch da Ishtar pelo clone ao lado rebaixava a dependencia
para a versao velha dele. Correcao: amostrador canonico e
hash de detalhe viraram fallback local no EET com a mesma
conta e os mesmos valores, lendo so campos publicos antigos
do `World`, sem exigir pull do Enki. A Ishtar entra por
revisao git exata buscada pelo cargo, clone local ao lado
nao manda mais na versao.

## Cidade em chunks sob demanda 0.18.3

Erro de Mateus em 2026-12-30 na Intel UHD Graphics 620: o
passe da cidade subia LOD0 e LOD1 inteiros na criacao, um
buffer so por LOD com vertice duplicado por triangulo. O
LOD0 de 2895998 triangulos pedia buffer de 417023712 bytes
contra teto de 256 MB por buffer e a janela fechava antes
do primeiro quadro.

Correcao: nada da cidade sobe na criacao do passe. Grupo
entra na GPU sob demanda, perto primeiro, em chunks
indexados de verdade com vertice uma vez por material e
teto de 16 MiB por chunk derivado do limite real do
device. Orcamento residente de 96 MiB somando grupos e
LODs, subida de ate 40 MiB por quadro, despejo do grupo
fora de vista mais antigo quando o orcamento aperta e
grupo distante esperando em vez de estourar memoria.
LOD0 perto, LOD1 longe e culling por grupo seguem como
antes, agora decidindo tambem o que fica residente.

## Colisao e navegacao na cidade 0.18.4

Auditoria da caminhada na cidade do Marduk, Enki intocado:
o `walk` so colidia com o chao do terreno, entao o player
atravessava parede, muralha e estrutura, afundava na
plataforma e na rua desenhadas e caia no rio ao cruzar a
ponte, porque tabuleiro nao era chao.

Correcao: indice espacial de colisao sobre o LOD0 nas
coordenadas da malha, grade de 8 m e lista curta de
triangulos grandes. Piso caminhavel e triangulo com normal
para cima, rua, praca, plataforma, piso interior, degrau,
rampa e tabuleiro de ponte; o chao da caminhada e o maior
piso ate um degrau de 0,62 m acima dos pes, ou o terreno.
Bloqueio e triangulo inclinado ou vertical, parede,
muralha, estrutura, folha de porta e guarda-corpo, com
capsula vertical de raio 0,32 m contra o triangulo em 3D,
movimento eixo a eixo deslizando e subpasso de 0,20 m.
`vao_escuro` nao colide, e o fundo do vao de porta fechada,
a folha fechada bloqueia e a aberta deixa o vao livre;
`agua` e `folha` tambem nao. Vao de porta e portao de
muralha passam pela ausencia de geometria. A troca de
regiao do streaming so muda o deslocamento da cidade, o
indice nao e reconstruido, e o pouso na troca usa o piso
da cidade, em cima da ponte nao derruba no rio. Arvore em
rua, estrutura, caminho e ponte segue apagada pelas zonas
de limpeza do Marduk. Auditoria de margem nova no preparo
de cidade `mundo_enki`: conta triangulo de parede, telhado
ou tecido sobre agua profunda fora de grupo `caminho_*` e
avisa forte, sem apagar geometria; disposicao de lote e
do gerador.

Medido headless nesta VM, sem GPU: smoke com 111 checagens
passou, as novas provando parede segurando, porta aberta
passando no piso interior, porta fechada segurando,
muralha segurando, portao passando, ponte atravessada
sobre canal de leito 3 m abaixo do tabuleiro, guarda-corpo
segurando a lateral, soleira subivel, porta passando com
deslocamento de regiao e auditoria de margem contando so
parede de assentamento sobre agua. Na malha real de
537362 triangulos da `saida` do Marduk o indice monta em
33,5 ms, 113682 pisos, 417046 bloqueios, 16384 sem
colisao, 939547 entradas de grade, cerca de 23,5 MiB, e
20000 passos de movimento custam 28 microssegundos por
passo; a varredura na muralha real bloqueia na parede e
passa pelo portao, parando depois nos postes da estrada
central, obstaculo legitimo com passagem entre eles.
Limite honesto: voo continua sem colisao de proposito,
pulo monta parapeito e guarda-corpo baixo, e quadro
visual e tempo de GPU seguem prova na maquina de Mateus,
esta VM nao tem GPU nem display.
