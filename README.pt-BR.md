# VaptVupt

Codec de compressão LZ + tANS em Rust, com implementação de referência em C11 e a
mesma ABI C, sem dependências de runtime de terceiros, com
formato aberto e decodificadores de referência em Python e JavaScript que
reproduzem byte a byte a saída padrão do codificador.

**Código-fonte atual: 3.0.0** (branch `v260-master`).
**Última versão com tag e downloads: [v3.0.0](https://git.securityops.com.br/cristiancmoises/vaptvupt-codec/releases/tag/v3.0.0).**

Copyright 2026 Cristian Cezar Moisés. O codec, a CLI, os testes e a
documentação de autoria própria são licenciados sob Apache-2.0. A implementação
derivada de XXH64 preserva a licença BSD-2-Clause; consulte `NOTICE`.

Leia também a [documentação técnica em português](DOCUMENTACAO.pt-BR.md) e a
[documentação normativa em inglês](FORMAT.md). **[English README](README.md)**.

## O que mudou na 3.0.0

O codec agora roda em Rust. `make` gera a CLI em Rust, e a
`libvaptvupt_c_api.a` oferece todas as funções C declaradas em `include/`,
então programas C só precisam ser religados. A saída é idêntica byte a byte
à do codec C, o formato no fio não mudou e o código C continua como oráculo
de teste (`make vaptvupt-c`). Veja o
[histórico da 3.0.0](CHANGELOG.md#v300--rust-codec-with-the-c-abi) para o
porte, os gates de paridade e a velocidade medida em relação ao C.

A seção [Velocidade do Rust e do C](#velocidade-do-rust-e-do-c-v300) compara
os dois backends com os mesmos programas C, e o [SECURITY.md](SECURITY.md)
descreve os gates de paridade e o fuzzing diferencial do Rust contra o C
(sob ASan e UBSan, 85 mil entradas sem divergência). Problema conhecido: uma
falha de alocação encerra o processo em partes do codificador e da CLI em
Rust, onde o C retorna um erro; a decodificação não é afetada.

## O que mudou na 2.65.14

O estimador de tamanho Huffman trata os casos de zero ou um símbolo antes
de montar a árvore. Isso corrige um aviso da compilação estrita com GCC 13
sem alterar a ordem das fusões nem os bytes nos casos comparados. O CI
em Rust também verifica a leitura de quadros gerados pela CLI em C da 2.65.13.
Veja o [histórico da 2.65.14](CHANGELOG.md#v26514--reusable-fast-page-maps-and-rust-readers).

O modo FAST reutiliza o mapa de posições sem compartilhar o histórico entre
páginas. Em chamadas individuais de até 64 KiB, o mapa e a cadeia ocupam
juntos até 640 KiB. Novos testes cobrem saídas pequenas, tamanhos excessivos
e falhas na criação das threads. Consulte os [limites de integração](DOCUMENTACAO.pt-BR.md),
as [medições](bench/COMPARISON.md) e o [escopo da verificação](FORMAL_AUDIT.md).

Aplicações Rust podem [decodificar páginas FAST com tokens simples](rust/plain-tokens)
e [calcular o checksum XXH64](rust/xxh64) sem alocar memória. Para processar dados em partes, inicialize com
`Xxh64::new(0)`, chame `update` para cada parte e leia o checksum com `digest`.
A árvore de desenvolvimento inclui um [decodificador de quadros em Rust](rust/decoder)
que lê a saída atual de todos os modos, de uma vez ou em partes, e um
[codificador em Rust](rust/encoder) cuja saída é idêntica à do codificador C em todos os modos, de uma vez ou em
fluxo,
etapas da migração para Rust prevista para a 3.0.0. Execute
`make rust-checksum-test rust-tokens-test rust-decoder-test rust-decoder-parity
rust-encoder-test rust-encoder-parity` para verificar os componentes
Rust e `make test` para testar o codec C e as ferramentas de referência.

Na compilação otimizada com Clang de 13 de dezembro, passaram as 40 verificações
dos três programas de teste em C `test_sprint6`, `test_sprint7` e `test_sprint16`.

O novo [cabeçalho de páginas](include/vv_page.h) permite escolher entre
GPL-2.0-only e Apache-2.0. [COPYING.page](COPYING.page) detalha o alcance
da autorização. A [integração ao kernel](DOCUMENTACAO.pt-BR.md#prontidão-para-o-kernel-linux)
ainda requer a revisão da procedência do código e um backend testado.

No Linux, `make small-alloc-test mt-failure-test` verifica limites de alocação,
limpeza dos dados temporários e falhas na criação das threads. Para comparar
compilações confiáveis, execute
`python3 tests/version_parity.py /caminho/2.65.13/vaptvupt ./vaptvupt`.
O teste compara 201 pares de quadros e lê cada saída com as duas versões.

### Velocidade do Rust e do C (v3.0.0)

O codec em Rust gera os mesmos bytes que o C, então a comparação é de
velocidade. O `bench/compare_backends.py` liga os mesmos programas C uma vez
ao código C e outra ao arquivo Rust, e gera estas tabelas a partir do seu
JSON. A primeira tabela mede arquivos inteiros do corpus Silesia com
`vv_compress` e `vv_decompress`; a segunda roda o
`bench/bench_page_profile.c` em páginas independentes de 4 KiB, ao lado de
LZ4 e Zstd.

<!-- compare_backends:begin (gerado por bench/compare_backends.py markdown; não editar) -->
Measured 2026-12-24 at commit `8237395` on 13th Gen Intel(R) Core(TM) i7-13700HX (CPU 4), Linux 7.4.0; gcc (GCC) 14.3.0; rustc 1.98.1 (48a229cea 2026-09-01) (built from a source tarball). C: -O3 -flto, -mavx2 for vv_simd.c and vv_decoder.c. Rust: rustc -O, staticlib through the C ABI. best of 5 batches of at least 500 ms; one frame per file; default options except mode (XXH64 on).

| File | Mode | Ratio | Rust encode MiB/s | C encode MiB/s | Rust decode MiB/s | C decode MiB/s |
|---|---|---:|---:|---:|---:|---:|
| dickens | fast | 1.992 | 79.3 | 99.2 | 1449.9 | 1896.1 |
| dickens | balanced | 2.503 | 24.9 | 24.4 | 472.7 | 658.0 |
| dickens | extreme | 2.547 | 18.6 | 18.2 | 471.0 | 678.5 |
| mozilla | fast | 2.107 | 109.3 | 140.4 | 1779.2 | 1402.7 |
| mozilla | balanced | 2.663 | 43.9 | 46.8 | 672.5 | 829.4 |
| mozilla | extreme | 2.993 | 0.7 | 0.7 | 706.0 | 865.2 |
| mr | fast | 2.036 | 118.5 | 148.1 | 1739.1 | 1688.5 |
| mr | balanced | 2.727 | 36.4 | 39.0 | 610.1 | 802.9 |
| mr | extreme | 2.819 | 1.1 | 1.3 | 672.8 | 771.6 |
| nci | fast | 6.660 | 272.2 | 378.2 | 2888.8 | 2982.3 |
| nci | balanced | 11.428 | 129.7 | 145.8 | 1400.0 | 1549.4 |
| nci | extreme | 15.875 | 1.8 | 1.9 | 1612.9 | 1799.3 |
| ooffice | fast | 1.592 | 76.8 | 90.6 | 1718.5 | 1813.4 |
| ooffice | balanced | 1.969 | 19.9 | 21.2 | 414.2 | 515.8 |
| ooffice | extreme | 1.976 | 18.1 | 19.0 | 419.3 | 511.9 |
| osdb | fast | 2.424 | 129.4 | 155.3 | 2233.1 | 2659.4 |
| osdb | balanced | 2.874 | 38.5 | 40.3 | 917.5 | 1043.6 |
| osdb | extreme | 2.961 | 1.2 | 1.3 | 884.6 | 1024.7 |
| reymont | fast | 2.333 | 99.4 | 124.7 | 1415.6 | 1559.7 |
| reymont | balanced | 3.366 | 33.6 | 35.6 | 626.0 | 785.7 |
| reymont | extreme | 3.859 | 1.1 | 1.4 | 726.1 | 832.6 |
| samba | fast | 3.114 | 164.9 | 205.5 | 2084.7 | 2208.3 |
| samba | balanced | 4.133 | 65.4 | 68.3 | 864.1 | 1043.4 |
| samba | extreme | 4.921 | 1.2 | 1.3 | 991.5 | 1126.4 |
| sao | fast | 1.195 | 64.8 | 76.9 | 1628.9 | 1882.5 |
| sao | balanced | 1.350 | 16.2 | 16.4 | 444.4 | 604.8 |
| sao | extreme | 1.356 | 15.1 | 15.2 | 448.2 | 608.6 |
| webster | fast | 2.519 | 96.4 | 122.4 | 1593.7 | 1893.6 |
| webster | balanced | 3.466 | 35.2 | 38.7 | 666.2 | 802.6 |
| webster | extreme | 4.042 | 0.6 | 0.7 | 767.2 | 828.0 |
| x-ray | fast | 1.097 | 129.5 | 154.7 | 3024.3 | 3877.2 |
| x-ray | balanced | 1.394 | 16.1 | 17.4 | 313.4 | 414.6 |
| x-ray | extreme | 1.395 | 15.9 | 17.3 | 308.5 | 413.1 |
| xml | fast | 5.252 | 225.8 | 276.5 | 2462.5 | 2648.3 |
| xml | balanced | 8.130 | 98.4 | 103.8 | 1307.6 | 1414.0 |
| xml | extreme | 9.820 | 2.0 | 2.2 | 1501.1 | 1620.4 |

bench_page_profile.c, 4 KiB pages, --pages 8, median of batches; checksums off; LZ4 raw blocks.

| Codec | Backend | Fixture | Mean bytes | Encode MiB/s | Decode MiB/s |
|---|---|---|---:|---:|---:|
| VaptVupt FAST context | Rust | text | 1419.0 | 152.3 | 1704.0 |
| VaptVupt FAST context | C | text | 1419.0 | 205.9 | 1662.5 |
| LZ4 | — | text | 1664.1 | 788.1 | 3488.0 |
| Zstd level 1 | — | text | 828.5 | 223.8 | 742.8 |
| Zstd level 3 | — | text | 781.9 | 270.7 | 1018.2 |
| Zstd level 9 | — | text | 699.6 | 28.9 | 1071.7 |
| VaptVupt FAST context | Rust | records | 2191.9 | 175.2 | 6077.1 |
| VaptVupt FAST context | C | records | 2191.9 | 206.5 | 6415.4 |
| LZ4 | — | records | 2164.2 | 991.1 | 13760.0 |
| Zstd level 1 | — | records | 1758.8 | 307.9 | 3064.5 |
| Zstd level 3 | — | records | 1758.8 | 252.9 | 3059.4 |
| Zstd level 9 | — | records | 1757.8 | 77.8 | 3073.8 |
| VaptVupt FAST context | Rust | random | 4116.0 | 806.6 | 55043.2 |
| VaptVupt FAST context | C | random | 4116.0 | 946.6 | 102717.7 |
| LZ4 | — | random | 4114.0 | 3466.5 | 86316.4 |
| Zstd level 1 | — | random | 4106.0 | 1246.4 | 83223.3 |
| Zstd level 3 | — | random | 4106.0 | 881.9 | 84558.2 |
| Zstd level 9 | — | random | 4106.0 | 163.9 | 83404.5 |
<!-- compare_backends:end -->

O laptop não estava ocioso: a medição começou com carga média de 5,5 em
1 minuto, que caiu abaixo de 2 em poucos minutos e era 1,0 no fim; os
primeiros arquivos (dickens, mozilla) podem ter valores um pouco menores nos
dois backends. Em arquivos inteiros, o Rust comprime a 72-103% da velocidade
do C e descomprime a 69-127%; a descompressão FAST de mozilla e mr é mais
rápida em Rust. Em páginas de texto de 4 KiB, o Rust descomprime a 102% do C
e comprime a 74%; páginas incompressíveis continuam mais lentas em Rust.

Para reproduzir: `python3 bench/compare_backends.py run --out r.json --cpu 4
ARQUIVO...` e `python3 bench/compare_backends.py markdown r.json`; a tabela de
páginas precisa dos arquivos de desenvolvimento do LZ4 e do Zstd.

### Histórico: contextos reutilizados com texto de 4 KiB (codec C 2.65.14, 18/12/2026)

| Codec | Média em bytes | Compressão em MB/s | Descompressão em MB/s |
|---|---:|---:|---:|
| VaptVupt FAST | 1419,0 | 214,8 | 2416,5 |
| LZ4 | 1664,1 | 775,7 | 3501,8 |
| Zstd nível 1 | 828,5 | 222,6 | 747,5 |
| Zstd nível 3 | 781,9 | 267,5 | 1002,2 |
| Zstd nível 9 | 699,6 | 28,7 | 1057,1 |

Em 12/12, neste teste sintético, o FAST levou 26,8% menos tempo para
comprimir que na versão 2.65.13. O LZ4 comprimiu mais rápido e o Zstd
nível 9 gerou os menores arquivos, mas comprimiu a 28,7 MB/s. Esses
conjuntos repetem oito páginas; com 64 páginas distintas o FAST
descomprimiu texto a 1087,2 MB/s, ainda à frente dos três níveis do
Zstd. Usamos o VaptVupt escalar, o LZ4 em blocos sem
cabeçalho e todos os codecs sem checksum. Consulte os [resultados por
tamanho de página e as condições do teste](bench/COMPARISON.md).

A compilação [com contexto menor](DOCUMENTACAO.pt-BR.md) reduz a memória
em aplicações que mantêm vários contextos de 4 KiB. Consulte as
[medições de memória e latência](bench/COMPARISON.md).

### Comparação da versão publicada (v2.65.13, medida em 30/09/2026)

O harness `bench/bench_pages.c` mediu texto sintético de 4 KiB em um processo
fixado na CPU 4: i7-13700HX, Linux 7.2.8, GCC 14.3.0 `-O3 -flto` e
`VV_DISABLE_SIMD=1` no VaptVupt. LZ4 1.10.0/Zstd 1.5.7 mantêm suas próprias
otimizações. São medianas de cinco lotes calibrados, não percentis de latência
de chamadas individuais. As APIs incluem sua preparação interna, mas não a
alocação dos buffers pelo chamador. VaptVupt inclui framing/XXH64; Zstd,
framing sem checksum; LZ4, blocos raw sem framing/checksum.

| API one-shot | Bytes comprimidos | Razão | Compressão MB/s | Descompressão MB/s |
|---|---:|---:|---:|---:|
| VaptVupt FAST | 1.412 | 2,901 | 93,396 | 1.514,648 |
| VaptVupt balanced | 956 | 4,285 | 13,362 | 97,903 |
| LZ4 padrão | 1.652 | 2,479 | 529,302 | 2.325,752 |
| Zstd nível 1 | 829 | 4,941 | 138,498 | 447,251 |
| Zstd nível 3 | 778 | 5,265 | 166,446 | 569,085 |

A execução completa cobre 60 perfis de texto, registros, dados aleatórios e
repetidos em 4/16/64 KiB. Não demonstra substituição de LZ4/Zstd. Cinco pares
separados 2.65.12/2.65.13 reduziram a latência extreme em 56,27% para palavras
variadas de 64 bytes e 22,84% em 4 KiB; balanced melhorou 6,72% e 2,65%.
Os bytes correspondentes são idênticos. Os controles acima de 4 KiB incluem
perda de 1,03% no balanced aleatório de 4097 bytes. As execuções anteriores
ruidosas também foram preservadas nos detalhes.
Consulte [os detalhes da medição](bench/COMPARISON.md).

### Perfil histórico de contextos limitados (medido em 06/09/2026)

O commit `a14e09f` foi medido in-process com 64 páginas independentes de texto
sintético de 4 KiB, fixado na CPU 4. VaptVupt foi compilado sem intrínsecos e
sem autovetorização do compilador; LZ4 1.10.0 e Zstd 1.5.7 mantiveram as suas
compilações userspace instaladas. A tabela inclui o framing de cada formato e
mostra a latência p50 de chamadas individuais e o throughput em lote. Não é
uma medição de kernel, zram nem uma certificação general-register-only.

| API | Razão | Compressão p50 (µs) | Descompressão p50 (µs) | Compressão MB/s | Descompressão MB/s |
|---|---:|---:|---:|---:|---:|
| Contexto FAST do VaptVupt, sem checksum | 2,868 | 62,536 | 9,206 | 65,7 | 486,2 |
| LZ4 extState | 2,454 | 12,636 | 2,851 | 339,6 | 1495,0 |
| Contexto Zstd, nível 1, sem checksum | 4,927 | 42,057 | 13,337 | 99,4 | 320,1 |

Este perfil não sustenta afirmar que VaptVupt substitui LZ4 ou Zstd: LZ4 foi
mais rápido neste caso, enquanto Zstd obteve a melhor razão. A evidência
CSV/JSON completa tem 216 perfis de 4/16/64 KiB e seis fixtures sintéticos;
LZO-RLE e execução no kernel não estavam disponíveis. A reprodução e as
ressalvas estão em [bench/COMPARISON.md](bench/COMPARISON.md).

Na comparação `9adffc7` → `0e44ff8`, o contexto FAST com memória do chamador
passou a usar posições de 16 bits no matcher limitado. O workspace consultado
caiu de 1.070.264 para 537.800 bytes em 4 KiB, de 1.131.752 para 574.712 em
16 KiB e de 1.377.705 para 722.361 em 64 KiB. Três pares alternados preservaram
2.304 frames byte a byte. Os resultados em lote mais fortes fora dos controles
foram −12,69% de latência em registros de 16 KiB e −36,53% em páginas
aleatórias de 16 KiB; texto de 4 KiB foi instável e não é apresentado como
ganho repetível.

A comparação final `fa86b27` → `a14e09f` usou seis pares, 216 observações
pareadas de perfil e preservou novamente os 2.304 frames. Limpar densamente as
raízes em exatamente 4 KiB reduziu a latência de compressão em lote em 31,71%
para dados aleatórios, 16,22% para registros e 39,13% para repetições. Texto
melhorou apenas 1,07% e dividiu os pares em três para cada lado, portanto é uma
observação pequena e ruidosa. A comparação dos binários completos também
registrou perda de 2,36% no lote de descompressão de registros de 64 KiB em
todos os pares e de 12,24% no p95 individual de texto de 4 KiB em cinco deles.

A medição pareada isolando o encoder contra v2.65.10 encontrou compressão
fast 2,7× mais rápida em texto de 1 KiB e ganho de 10,7% em 4 KiB; os controles
maiores ficaram dentro de ±0,4%. No caminho one-shot comum, a cadeia menor
deixa de solicitar 240 KiB para uma entrada de 4 KiB na janela padrão, mas o
mapa hash primário de 32 bits desse caminho ainda solicita 1 MiB. Isso é
separado do contexto fornecido pelo chamador descrito acima, cujo mapa de
16 bits ocupa 512 KiB. A saída válida comprimida permaneceu byte-idêntica nos
casos medidos. Metodologia e controles em
[bench/COMPARISON.md](bench/COMPARISON.md).

No release anterior, v2.65.10, remover o matcher hash4 não utilizado reduziu a memória
solicitada em 512 KiB na janela padrão e em até 64,25 MiB na maior janela.
Microbenchmarks internos pareados contra v2.65.9 mediram +32,3% de throughput
em texto de 1 KiB no modo fast, +19,7% em 4 KiB e +17,2%/+39,6% em 1 MiB
aleatório nos modos fast/balanced. Texto de 1 MiB ficou aproximadamente
inalterado; tamanhos e hashes comprimidos coincidiram em todos os casos medidos.
São medições in-process, com limites e metodologia em
[bench/COMPARISON.md](bench/COMPARISON.md); a redução de alocação não implica
igual redução de RSS.

### Suite histórica generated-v1 do v2.65.10 (medida em 06/09/2026)

Medição do v2.65.10 a partir do commit limpo `9d9433d`, em 06/09/2026,
por subprocesso em Intel Core i7-13700HX, Linux 7.2.3 e gcc 14.3,
fixada no core 2. Cada célula é a mediana de 7 execuções após 1 aquecimento;
zstd 1.5.6 usou uma thread e lz4 é 1.10. Todas as saídas decodificadas foram
verificadas por SHA-256. As células mostram
`razão @ compressão/decodificação MB/s`.
São tempos históricos do v2.65.10, não medições do v2.65.13.

| file | vv-fast | vv-balanced | lz4-1 | zstd-1 | zstd-3 |
|---|---|---|---|---|---|
| text.txt | 3.707 @141.3/397.5 | 7.055 @62.3/346.3 | 2.907 @280.6/381.4 | 5.768 @202.5/346.2 | 6.198 @185.6/356.1 |
| records.jsonl | 3.142 @138.8/419.6 | 5.707 @53.8/353.6 | 3.505 @285.5/405.4 | 7.071 @216.8/344.5 | 6.521 @187.6/339.2 |
| records.bin | 1.347 @79.8/414.5 | 2.016 @18.6/249.5 | 1.371 @255.4/414.2 | 1.934 @191.9/348.5 | 2.183 @126.5/308.9 |
| random.bin | 1.000 @383.3/443.8 | 1.000 @265.5/437.3 | 1.000 @397.3/385.8 | 1.000 @323.3/357.2 | 1.000 @280.3/343.9 |

O resultado é modesto e depende da carga, não estabelece uma ordem universal.
Nesta suite, `vv-balanced` obtém a melhor razão em texto e pequena vantagem de
decodificação sobre zstd-1/3 no JSON gerado, mas zstd comprime esses dados muito
mais rápido e tem razão melhor no JSON. `vv-fast` supera lz4-1 em razão no
texto, mas não no JSON nem nos registros binários; lz4 comprime mais rápido.
Em dados aleatórios, fast alcança 383,3 MB/s na compressão contra 397,3 MB/s
do lz4-1; todos produzem saída de tamanho próximo ao original. Meça os dados reais.

Para reproduzir, coloque lz4 1.10 no início de `PATH`:

```sh
PATH=/caminho/para/lz4-1.10/bin:$PATH taskset -c 2 \
  python3 bench/competitive.py --generated-suite --vv ./vaptvupt \
  --runs 7 --warmups 1 --csv generated-v1.csv --json generated-v1.json
```

### Recorte do corpus histórico de 11 arquivos (medido em 2026-07; revalidado em 2026-09)

O release 2.65.9 mantém a saída one-shot compatível e byte-idêntica ao corpus
medido em julho de 2026. A validação de setembro de 2026 confirmou tamanhos e
round-trips; as velocidades abaixo continuam identificadas com o host e a
data originais, sem apresentar números históricos como uma nova medição. Esta
tabela complementa, sem substituir, a suite generated-v1 acima.

Este recorte e a tabela completa em [bench/COMPARISON.md](bench/COMPARISON.md)
registram execuções de tempo distintas de julho dentro da mesma família de
benchmark: as razões coincidem, mas cada documento preserva suas próprias
velocidades. O guia de comparação contém o corpus completo e a metodologia.

| arquivo | vv-balanced | vv-extreme | zstd-3 | zstd-9 | lz4-1 |
|---|---|---|---|---|---|
| access.log | 6,322 @46/375 | 8,045 @2/459 | 6,496 @241/329 | 8,238 @58/551 | 4,070 @195/209 |
| data.json | **5,435 @68/552** | **6,078 @2/484** | 5,241 @150/603 | 5,801 @62/674 | 2,889 @329/216 |
| table.csv | **3,210 @26/320** | 3,728 @1/290 | 3,189 @117/292 | 3,811 @35/318 | 2,053 @242/366 |
| catalog.xml | 11,195 @51/382 | **13,559 @2/505** | 11,897 @205/228 | 12,563 @63/452 | — |
| text.md | 2,772 @29/297 | 2,812 @5/204 | 2,872 @40/199 | 3,146 @26/195 | — |
| sensors.bin | **1,398 @13/237** | — | 1,176 @119/134 | — | — |
| structs.bin | **1,719 @13/314** | — | 1,595 @86/250 | 1,600 @41/268 | — |

Cada célula é `razão @ compressão/decodificação MB/s`; razão maior é melhor.

No v2.65.9, as tabelas tANS de decodificação de sequências são construídas
diretamente, eliminando 4 KiB do scratch das tabelas de sequência por bloco
(52 para 48 KiB). Uma medição pareada, in-process e com CPU fixada observou
+0,40% em texto e +1,21% em JSON
(cerca de +0,80% de média geométrica); é um ganho pequeno e dependente da
carga, com saída no fio inalterada.

## Compilar e usar

```sh
make            # CLI Rust (./vaptvupt)
make vaptvupt-c # oráculo de referência C11 (./vaptvupt-c)
make test       # suite completa: test-c + rust-test
make install    # instala ./vaptvupt, libvaptvupt_c_api.a e include/*.h (PREFIX/DESTDIR)
vaptvupt -c -m balanced -o arquivo.zupt arquivo
vaptvupt -d -o arquivo.out arquivo.zupt
```

`-w N` aceita janelas de 1 KiB a 16 MiB (`10..24`, ou `0` automático).
`--bcj`, `--bcj-arm64` e `--auto-filter` são filtros reversíveis opcionais;
x86 e ARM64 são mutuamente exclusivos, e o decodificador rejeita um frame que
marque ambos. `-A 0` seleciona aceleração automática (fast=2,
balanced/extreme=1); `-D N` ajusta a profundidade
do encadeamento. Consulte a [documentação técnica](DOCUMENTACAO.pt-BR.md)
antes de aceitar dados não confiáveis.

Os crates Rust usam só a biblioteca padrão do Rust, e os programas C só a
biblioteca padrão do C; não há crates nem bibliotecas de terceiros. Instale
um toolchain C e o `rustc` 1.80 ou mais recente (Arch e Fedora já trazem um
`rustc` atual; em distribuições com versão antiga, use o toolchain de
[rust-lang.org](https://www.rust-lang.org/tools/install)). O Cargo não é
necessário. `make vaptvupt-c test-c` compila e testa a referência C só com um
compilador C.

`make clean && make SIMD=0` desativa intrinsics e dispatch SIMD do codec C.

As suites Sprint 6 e Sprint 16 mantêm limites de decodificação de 500 MB/s
e 100 MB/s nos respectivos fixtures, além de conferir comprimentos e bytes
decodificados. Meça a velocidade com um build otimizado; sanitizadores e
disputa por CPU podem reprovar esses limites. Preserve essas falhas e relate
as verificações de correção e as medições otimizadas separadamente.

`make scalar-test` compila o núcleo com registradores gerais em x86-64/AArch64
e executa onze suites em userspace; a biblioteca C do sistema continua sendo
usada. Não é um build de kernel nem uma aprovação dos limites de stack.

## Pacote do release

A [release v3.0.0](https://git.securityops.com.br/cristiancmoises/vaptvupt-codec/releases/tag/v3.0.0) oferece o pacote Zupt de código-fonte sem
criptografia `vaptvupt-codec-3.0.0-source.zupt`, gerado a partir da tag Git
assinada, com `SHA256SUMS`, sua assinatura `SHA256SUMS.asc` e a chave da
release. A 3.0.0 não traz binário pronto; compile a CLI com `make`, ou uma CLI
estática para Linux com `make static-cli` (veja a licença no
[DEPLOY.md](DEPLOY.md)). A
[release v2.65.14](https://git.securityops.com.br/cristiancmoises/vaptvupt-codec/releases/tag/v2.65.14)
mantém sua CLI C estática para Linux x86-64, e os `.tar.gz` antigos continuam
intactos.

Valide `SHA256SUMS.asc` com a chave da release, depois de conferir a impressão
digital da chave por uma fonte confiável, e compare o arquivo baixado com sua
entrada em `SHA256SUMS`. Com Zupt 5.2.9 ou mais recente:

```sh
zupt list vaptvupt-codec-3.0.0-source.zupt
zupt test vaptvupt-codec-3.0.0-source.zupt
zupt extract -o ./vaptvupt-codec-3.0.0 \
  vaptvupt-codec-3.0.0-source.zupt
```

O comando equivalente para criar o pacote com compressão máxima é:

```sh
zupt compress --vv -l 9 vaptvupt-codec-3.0.0-source.zupt \
  vaptvupt-codec-3.0.0/
```

Este arquivo é um contêiner de archive do Zupt, não um único frame bruto
criado pela CLI `vaptvupt`.

## Segurança e integração

Desde o v2.65.11, os helpers literais Huffman/ANS de um e quatro streams aceitam
workspaces exclusivos do chamador, com consultas de tamanho/alinhamento. Os
blocos S/T reutilizam a arena de 48 KiB das tabelas de sequência durante a
decodificação literal. Isso elimina essa alocação de tabela, não todas as
alocações do decodificador. ANS literal de um/quatro streams agora constrói
as tabelas diretamente, removendo 4 KiB de scratch de espalhamento da stack;
isso não aprova o orçamento total de stack para o kernel.
Consulte os contratos em `include/vv_huffman.h`
e `include/vv_ans.h` antes de usar essas APIs de nível inferior.

O v2.65.10 corrige corrupção ao alternar `format_v2` em `vv_cstream_reset`.
O decodificador exige o byte terminador das extensões de comprimento dos
tokens e respeita a janela declarada no frame; chamadas após a conclusão do
stream preservam `written` cumulativo. Também corrige shift/overflow na escrita
de bits Huffman, rejeita bitstreams Huffman truncados e valida as somas de
frequências ANS antes de construir as tabelas. A CLI rejeita opções numéricas
malformadas e modos desconhecidos, e retorna erro se a gravação falhar no
flush/fechamento. Cada falha de subcomando Python agora interrompe `make test`.
O layout válido do formato permanece compatível.

O decodificador verifica limites, rejeita frames malformados e nunca substitui
autenticação. O checksum XXH64 detecta corrupção acidental, não adulteração;
use AEAD na camada chamadora. A API de streaming exige o mesmo buffer de saída
estável em todas as chamadas.

As regressões novas cobrem endpoints exatos de headers, blocos e footers
truncados, comprimentos comprimidos/descomprimidos excessivos, fronteiras
multiframe, nova tentativa após capacidade insuficiente no streaming e as duas
fases de prefetch AVX2. Essas checagens preservam os bytes de frames válidos.

No streaming, o v2.65.9 aplica a inversa BCJ exatamente uma vez no fim do frame:
depois de validar o checksum, ou logo após o último bloco quando não há
checksum. Há regressões de frame inteiro e dividido para x86/ARM64 com checksum
ligado e desligado. `vv_compress` rejeita modos fora do enum e filtros x86 e
ARM64 simultâneos com `VV_ERR_PARAM`. O encoder de streaming rejeita modos
inválidos e qualquer opção BCJ, que exige o caminho one-shot, em vez de ignorar
o filtro silenciosamente. `make test` também verifica a equivalência
das tabelas tANS diretas, além do fuzz diferencial, corpus negativo, testes de
DoS/OOM e referências Python/JavaScript quando Node está disponível. Uma
candidata SEQ com literal não terminal acima de 65.535 bytes agora é rejeitada
em favor de um bloco alternativo sem perda, em vez de gerar frame
indecodificável; `test_seq_v2` cobre o caso direto e o round-trip (21/21). O
Python e JavaScript agora consomem entradas LL finais com o mesmo limite de
iterações de C, evitando término prematuro e loops em entrada corrompida. As
duas referências rejeitam cabeçalhos BCJ duplos e aplicam as inversas exatas
x86/AArch64 depois do checksum; fixtures checksum on/off confirmam a saída
atual byte a byte. C continua canônico para o conjunto legado H/A/I/C; Python
mantém suporte limitado a A, enquanto JavaScript omite essas tags antigas. O
sweep OOM valida o round-trip-base antes de injetar falhas. A cópia privada de entrada
usada pelo BCJ one-shot agora é
zerada explicitamente antes de `free()`; `test_secure_zero` cobre a conclusão
desse caminho e o round-trip sob sanitizers, sem alegar inspeção da memória
depois de liberada.

O harness formal de `read_ext_len` foi atualizado para a rejeição de extensões
sem terminador, mas CBMC não estava disponível nesta validação. Não houve nova
aprovação formal dessa implementação; testes de regressão e sanitizers são a
evidência atual. O escopo histórico está em
[verification/README.md](verification/README.md).

Copyright 2026 Cristian Cezar Moisés.

O código e a documentação de autoria própria são licenciados sob Apache-2.0;
consulte `LICENSE`. `src/vv_xxh64.c` deriva do xxHash e permanece sob
BSD-2-Clause, com atribuição e termos preservados em `NOTICE`. Arquivos com
outro identificador SPDX permanecem sob a licença indicada neles.
Consulte [COPYING.page](COPYING.page) para a opção GPL-2.0-only sobre
as contribuições indicadas.
