# Documentação técnica VaptVupt (pt-BR)

Versão atual **2.65.14**, também a última publicação.
Este guia resume integração,
formato e limites de segurança em português; os documentos em inglês
[FORMAT.md](FORMAT.md), [SECURITY.md](SECURITY.md) e [INTEGRATION.md](INTEGRATION.md)
são as referências normativas completas. **[README em português](README.pt-BR.md)**
· **[English README](README.md)**.

Copyright 2026 Cristian Cezar Moisés. O material de autoria própria usa
Apache-2.0, com a opção adicional descrita em [COPYING.page](COPYING.page).
O arquivo derivado de XXH64 mantém BSD-2-Clause. Consulte
`LICENSE` e `NOTICE`.

## Checksum de quadros em Rust

O pacote `rust/xxh64` fornece a função
`vaptvupt_xxh64::hash(bytes: &[u8], seed: u64) -> u64` em Rust
`no_std`, sem dependências. Use a semente zero sobre o conteúdo
descomprimido de todos os blocos do quadro, em sequência, e compare
o resultado com o checksum little-endian
no rodapé. Em quadros BCJ, o checksum é calculado **antes** do filtro
inverso. XXH64 detecta corrupção acidental. A autenticação precisa de
um mecanismo próprio.

Na raiz do codec, `make rust-checksum-test` compara C e Rust com e sem
otimização, em entradas de até 64 KiB, com três sementes e fatias
desalinhadas. Para os vetores fixos do pacote, execute
`cargo test --offline --manifest-path rust/xxh64/Cargo.toml`. O codec
e o checksum incremental da API C continuam usando a implementação em C.

## Blocos FAST independentes em Rust

Para decodificar uma página FAST independente em Rust, o pacote
[`vaptvupt-plain-tokens`](rust/plain-tokens) recebe os tokens de um
único bloco tipo 1 da versão 1 com distâncias little-endian de 16 bits.
Passe os bytes **após** o campo de três bytes que informa o tamanho da
carga e uma fatia de saída com o tamanho descomprimido declarado, até
65.536 bytes. `decode_plain_tokens(payload, output)` retorna `Ok(())`
quando consome os tokens e preenche a saída exatamente. Em caso de erro,
descarte a saída, que pode estar parcialmente preenchida. Cabe ao chamador
validar cabeçalhos, limites do bloco e checksum. Para RAW, pode emprestar
uma fatia do próprio quadro. Os demais modos e o streaming usam a API C.

Execute `make rust-tokens-test` para testar com e sem otimização.
O teste percorre todos os prefixos truncados de entradas fixas com matches
sobrepostos, saída insuficiente, offsets independentes de entrada e saída
e reutilização após erros. As entradas cobrem páginas de 4, 16 e 64 KiB e
limites das extensões de comprimento.
Com uma CLI 2.65.13 confiável, execute
`make rust-token-parity BASELINE_CODEC=/caminho/vaptvupt-2.65.13`.
O teste usa os dois codificadores C, os dois decodificadores C e o leitor
Rust com páginas de 4, 16 e 64 KiB, com e sem checksum.

O decodificador de quadros em `rust/decoder` (desenvolvimento da 3.0.0)
decodifica quadros inteiros num buffer do chamador com `decompress` ou
`decompress_with`, seguindo as regras de `vv_decompress_flags` para
cabeçalho, blocos, offsets, checksum e BCJ. Ele decodifica blocos RAW, RLE
e COMPRESSED e os blocos ENTROPY SEQ ('S') e SEQ_V2 ('T') de todos os modos
atuais, além das tags antigas 'H', 'A', 'I' e 'C', que os codificadores atuais
não emitem mais. Só os blocos antigos alocam memória (até cerca de 4 MiB num
bloco 'C'); falha de alocação devolve `Error::OutOfMemory`. Os demais blocos
usam até cerca de 66 KiB de pilha.

`StreamDecoder` segue `vv_dstream_decompress_chunk`: passe cada parte da
entrada com o mesmo buffer de saída, que deve comportar o quadro inteiro;
`Progress` informa os bytes consumidos, o total já escrito e se o quadro
terminou. Ele decodifica um único quadro, ignora a entrada após o fim e,
depois de um erro, devolve `Error::Corrupt` até `reset`. Um buffer de saída
diferente devolve `Error::Param`. Como o decodificador C, ele copia cada parte
para um buffer interno que guarda o bloco incompleto. Execute
`make rust-decoder-test` e `make rust-decoder-parity` para comparar os
decodificadores Rust e C com quadros válidos e alterados.

O codificador em `rust/encoder` (desenvolvimento da 3.0.0) implementa os
modos FAST, balanced e extreme com `compress(src, dst, &Options)`; `compress_bound`
informa um tamanho suficiente para `dst`, como `vv_compress_bound`. Seus
quadros são idênticos aos de `vv_compress` em todos os tamanhos de janela e
com as opções de checksum, `depth`, `accel`, `no_rep`, `format_v2`,
`compat_v246_5` e filtros BCJ, e seus erros têm os mesmos códigos C. Ele
aloca uma tabela hash de 1 MiB, cadeias de até `4 << window_log` bytes, um
buffer de tokens de cerca de um bloco, cerca de 6 MiB de memória de entropia
por bloco de 1 MiB nos modos balanced e extreme, cerca de 24 MiB de estado do
parser ótimo por bloco de 1 MiB no modo extreme e, com filtro BCJ, uma cópia
da entrada. `StreamEncoder` segue `vv_cstream_compress_chunk`: um bloco por
parte de até 1 MiB, o cabeçalho com a primeira parte e o rodapé com a última,
tamanho de conteúdo 0, a janela configurada (16 quando omitida) e nenhum
filtro BCJ; `reset` inicia um novo quadro e pode mudar todas as opções exceto
a janela. `compress_chunked` produz os mesmos quadros independentes de
`vv_compress_mt`. `vaptvupt_encoder::entropy` expõe os codificadores de literais e de
sequências, e `make rust-entropy-parity` os compara com os codificadores C. Execute
`make rust-encoder-test` e `make rust-encoder-parity` para comparar os dois
codificadores.

O fluxo de compatibilidade Rust executa essas verificações e
`make rust-checksum-test` com Rust 1.80.0 e estável. A CLI de referência
2.65.13 vem do commit `455ab7b63e668348d184e8a96e2b0c2c734b0562`.
Para reproduzir a comparação, compile essa revisão com `make SIMD=0` em
uma árvore separada e informe o executável em `BASELINE_CODEC` na versão atual.

Em x86-64 GNU/Linux, Rust 1.80.0 passou nos oito testes de tokens com e sem
otimização, em 12.306 comparações de checksum com C por nível de otimização
e em 36 decodificações de tokens dos dois codificadores C em 12/12/2026.
A comparação de quadros verificou 219 pares idênticos e 876 decodificações C.
Os oito testes do leitor de páginas em espaço de usuário do VaptVupt Linux
também passaram com esse compilador. Os resultados cobrem o perfil de
páginas testado.

## Entradas independentes pequenas

Até 4096 bytes, os três modos inicializam somente as posições de hash
alcançáveis. Para entradas independentes de até 64 KiB, o modo FAST usa
512 KiB para o mapa e até 128 KiB para a cadeia de posições. A mesma
alocação contém as duas estruturas. Os tokens usam memória separada.
Balanced, extreme e streaming mantêm posições de 32 bits.

Se `vv_compress_bound` ou `vvz_compress_bound` devolver zero, o tamanho
calculado excede `SIZE_MAX`. Uma chamada individual com entrada acima de
`VV_MAX_ONESHOT_SIZE` retorna `VV_ERR_OVERFLOW` antes dos filtros.
Para arquivos maiores, use streaming ou divida os dados em quadros com
`vv_compress_mt`. Se a criação de uma thread falhar, a thread chamadora
processa os blocos pendentes. Se o mutex falhar, o processamento é sequencial.

## Limite de segurança

Trate todo frame recebido como não confiável. `vv_decompress()` e
`vv_dstream_decompress_chunk()` devem retornar erro limpo, sucesso ou fim de
frame; nunca confie no conteúdo para dimensionar memória sem impor `dst_cap`.
XXH64 é somente detecção de corrupção acidental. Para confidencialidade e
autenticidade, envolva o frame em AEAD (por exemplo, AES-GCM ou
ChaCha20-Poly1305) e não misture segredos com texto controlado pelo atacante.

O codec não protege contra exaustão de CPU/memória causada por codificação
`extreme`, concorrência do chamador, swap, dumps do sistema ou ataques de
side-channel. A aplicação deve impor limites de tamanho, tempo e processos.

## Formato e compatibilidade

Um frame contém cabeçalho de 16 bytes, blocos RAW/RLE/token/entropia e um
footer XXH64 opcional. A saída válida de 2.65.13 continua compatível com as
versões anteriores indicadas em [FORMAT.md](FORMAT.md). O campo `window_log`
deve estar entre 10 e 24; valores fora desse intervalo são rejeitados.
Desde v2.65.10, offsets também precisam respeitar a janela declarada, e toda
extensão de comprimento de token precisa de seu byte terminador, inclusive
quando a extensão vale zero.

No byte de flags, bit 0 indica footer XXH64, bit 1 é reservado e deve ser zero,
bit 2 indica BCJ x86 e bit 3 indica BCJ AArch64; bits 4–7 são reservados. Os
bits BCJ x86 e AArch64 são mutuamente exclusivos em uma saída válida. No
one-shot, no streaming e em `vv_get_frame_info`, o decodificador rejeita um
cabeçalho com ambos ligados. No streaming, a inversa escolhida é aplicada uma
única vez sobre o frame completo, depois da validação do checksum ou, sem
checksum, depois do bloco final.
Offsets usam 2 bytes até `window_log=16` e 3 bytes até 24. O formato v2 (`T`)
é selecionado automaticamente para dados binários em balanced/extreme; use
`compat_v246_5_decoder` quando o consumidor precisar de decodificadores antigos.
Desde v2.65.11, fast ignora `format_v2` e mantém matches mínimos de quatro
bytes, exigidos pelos tokens simples. Isso corrige saída potencialmente
corrompida ao combinar fast com a opção v2; balanced/extreme continuam usando
matches mínimos de três bytes no formato T.

## API mínima

```c
vv_options_t opt;
vv_default_options(&opt);
opt.mode = VV_MODE_BALANCED;
int64_t n = vv_compress(src, src_len, dst, vv_compress_bound(src_len), &opt);
int64_t m = vv_decompress(dst, (size_t)n, out, out_cap);
```

Retorno negativo é erro (`VV_ERR_OVERFLOW`, `VV_ERR_CORRUPT`, `VV_ERR_PARAM`,
`VV_ERR_NOMEM`, entre outros). `vv_compress` retorna `VV_ERR_PARAM` para um
modo fora de `VV_MODE_ULTRA_FAST`, `VV_MODE_BALANCED` e `VV_MODE_EXTREME`, ou
quando `filter_x86` e `filter_arm64` são pedidos simultaneamente. O encoder de
streaming não pode aplicar um filtro de frame inteiro: `vv_cstream_create`
retorna NULL e `vv_cstream_reset` retorna `VV_ERR_PARAM` para modo inválido ou
qualquer opção BCJ; use `vv_compress` quando precisar do filtro. Na
descompressão streaming, `dst` deve ser o mesmo endereço
base em todas as chamadas; `written` é cumulativo e `consumed` é por chamada.
Isso inclui chamadas feitas após o estado de conclusão do decodificador.
`vv_cstream_reset` aplica as restrições de comprimento e o matcher hash3 do
novo `format_v2`; alternar v1/v2 agora equivale a criar um contexto novo,
corrigindo o caso de corrupção com matches longos. Se a alocação necessária
falhar, retorna `VV_ERR_NOMEM` antes de aceitar as novas opções.
Uma janela fora de 10..24 é rejeitada antes de qualquer cópia/transformação BCJ.
Entradas NULL com comprimento não nulo são inválidas. Em frames BCJ, não
publique os bytes parciais antes do retorno de conclusão: eles só recebem a
inversa no fim do frame. Para embedding simples,
`make amalg` gera `build/vaptvupt.c` e `build/vaptvupt.h`; valide com
`make amalg-verify`.

## Workspaces dos decodificadores literais

Os headers `include/vv_huffman.h` e `include/vv_ans.h` oferecem as variantes
`*_decode_with_workspace` e `*_decode4_with_workspace`. Consulte
`vvh_decode_workspace_size()`, `vvh_decode_workspace_alignment()`,
`vva_decode_workspace_size()` e `vva_decode_workspace_alignment()`; forneça uma região exclusiva,
alinhada, com capacidade suficiente e sem sobreposição com entrada/saída.
O conteúdo fica indefinido após a chamada, mas a região pode ser reutilizada
depois de qualquer retorno. Workspace nulo/desalinhado retorna `PARAM`;
capacidade insuficiente retorna `OVERFLOW`. `src_consumed` é obrigatório.
Consulte o contrato no header para o caso especial de zero literais.

Esses helpers não alocam suas tabelas. Os wrappers antigos mantêm a interface
e a alocação próprias; o decodificador ANS de contexto legado não está coberto.
Nos blocos S/T, a etapa literal reutiliza a arena existente de 48 KiB antes da
construção das tabelas de sequência. A decodificação do frame inteiro ainda
aloca buffers e não é uma API sem alocação.
Os caminhos ANS literais de um/quatro streams agora usam a construção direta
de tabelas e removem 4 KiB de scratch de espalhamento da stack. Com GCC 14.3
`-O3` sem LTO, os frames individuais medidos caíram de 4704 para 608 bytes e
de 5024 para 960 bytes. Isso não mede a soma da cadeia de chamadas nem aprova
limites do kernel; o encoder ANS de contexto legado ainda contém a matriz
local de normalização de 128 KiB.

Em compressões one-shot fast de até 4 KiB, o encoder inicializa apenas os
buckets alcançáveis pela entrada e reduz a cadeia ao tamanho útil. O hash de
18 bits permanece igual; isso reduz trabalho de preparação sem trocar o
formato por uma tabela hash menor com colisões diferentes.

## Verificação do release

```sh
make
make check-debug
make test
make amalg-verify
make scalar-test
```

`make clean && make SIMD=0` oferece um build sem intrinsics/dispatch SIMD do
codec. O gate `scalar-test` usa registradores gerais para os objetos do núcleo
em x86-64/AArch64 e roda onze suites em userspace. Ele continua ligado à libc,
não testa outro sistema operacional e não aprova orçamento de stack do kernel.

O conjunto inclui round-trip em todos os modos, fuzz diferencial C↔Python,
referências JavaScript, corpus negativo, reprodutores de DoS, falhas de
alocação e regressões de limites AVX2/SEQ. No v2.65.9, também compara a nova
construção direta das tabelas tANS com a construção histórica e cobre a inversa
BCJ no streaming em frames inteiros/divididos, x86/AArch64 e checksum
ligado/desligado. A tabela direta reduz o scratch das tabelas de sequência por
bloco de 52 para 48 KiB sem alterar a saída no fio. Execute também ASan+UBSan no
toolchain de destino; ferramentas formais ausentes no host devem ser
reportadas, não tratadas como uma aprovação silenciosa.

No v2.65.11, a capacidade do footer do frame, as caudas do checksum e os spans
do decoder são validados pela extensão restante antes de avançar um ponteiro.
As duas fases de prefetch AVX2 verificam a capacidade literal e o histórico de
match antes de formar o ponteiro de lookahead; `vv_xxh64(NULL, 0, ...)` é aceito
sem aritmética sobre ponteiro nulo. Regressões cobrem headers, blocos e footers
truncados, comprimentos comprimidos/descomprimidos excessivos, fronteiras
multiframe, nova tentativa após capacidade insuficiente no streaming e as duas
fases de prefetch. Essa limpeza de invariantes não é apresentada como correção
de crash observado; os bytes válidos codificados permanecem iguais.

O v2.65.10 inclui regressões para as transições de formato no reset, extensões
sem terminador, offsets além da janela e `written` após a conclusão. A escrita
de bits Huffman evita shift indefinido e overflow, bitstreams truncados são
rejeitados, e a decodificação ANS valida que a soma das frequências normalizadas
preenche exatamente a tabela. A CLI exige argumentos numéricos completos e
modos válidos, detecta falha de flush/fechamento da saída e tem testes de
contrato. `make test` propaga todas as falhas dos subcomandos Python.

O harness formal do leitor `read_ext_len` acompanha a nova rejeição de
terminadores ausentes, mas CBMC não estava disponível. A prova histórica desse
helper não certifica o código alterado; a evidência atual é dinâmica, com
regressões e sanitizers. Consulte [verification/README.md](verification/README.md)
para os helpers e limites cobertos historicamente.

O layout SEQ contém um `match_count` global: apenas entradas LL depois de todos
os matches podem ser sem match. Por isso, um literal acima de 65.535 bytes antes
de um match posterior não pode ser dividido no meio. O v2.65.9 rejeita essa
candidata SEQ e usa um bloco alternativo sem perda; `test_seq_v2` valida o caso
direto e um reproducer end-to-end determinístico (21/21). Python e JavaScript
agora consomem entradas LL finais com o limite de iterações equivalente ao de
C, rejeitam flags BCJ duplas e aplicam as inversas exatas x86/AArch64 depois da
validação do checksum. Fixtures checksum on/off confirmam a saída atual byte a
byte. C permanece canônico para o conjunto legado H/A/I/C; Python mantém suporte
limitado a A, enquanto JavaScript omite essas tags antigas. O sweep OOM confirma
o round-trip do fixture-base antes da injeção.
A cópia privada de entrada do BCJ one-shot é zerada explicitamente antes de
`free()`. O teste associado cobre a execução e o round-trip sob sanitizers; não
é uma prova direta do conteúdo da memória depois de liberada.

Para a comparação do release, `bench/competitive.py --generated-suite` cria a
suite determinística `generated-v1`, exige por padrão a matriz completa
vv-fast/vv-balanced/lz4-1/zstd-1/zstd-3 e verifica cada decodificação por
SHA-256. Use `--runs 7 --warmups 1 --csv ... --json ...`; o JSON registra a
proveniência do host e das ferramentas, e o CSV registra hashes e medições.
As tabelas históricas medem v2.65.10 em 06/09/2026; não representam tempos do
v2.65.13. Separadamente,
o microbenchmark interno de alocação do v2.65.10 contra v2.65.9 mediu +32,3%
em texto fast de 1 KiB e +17,2%/+39,6% em dados aleatórios de 1 MiB nos modos
fast/balanced, com saída comprimida idêntica. A remoção do hash4 não utilizado
evita solicitar 512 KiB por matcher na janela padrão, até 64,25 MiB na maior;
isso não mede redução de RSS. Metodologia e limites em
[bench/COMPARISON.md](bench/COMPARISON.md).

`bench/bench_pages.c` mede APIs one-shot em entradas sintéticas de 4, 16 e
64 KiB. A mediana padrão usa sete amostras depois de três aquecimentos e
calibração de pelo menos 50 ms por operação. Buffers do chamador ficam fora
do tempo; alocações internas ficam dentro. VV usa frame v1 com checksum,
LZ4 usa bloco cru sem checksum e Zstd usa frame com checksum padrão desligado.
Os bytes finais de cada lote são verificados fora da região cronometrada.
São páginas sintéticas quentes no cache, não resultados de zram ou filesystem.

## Contextos FAST com memória do chamador

As APIs de desenvolvimento `vv_fast_context_size`, `vv_fast_context_alignment`,
`vv_fast_context_init` e `vv_fast_context_compress` aceitam entradas independentes
de até 64 KiB. O chamador fornece armazenamento alinhado, mantém seu endereço
estável e usa cada contexto em uma operação por vez. A inicialização copia as
opções; exige modo FAST e rejeita BCJ, filtro automático e opções nulas.
Cada compressão reinicia o histórico e os offsets repetidos, sem alocação
interna. A saída precisa comportar `vv_compress_bound(src_len)` bytes.

Cada página com `n >= 4` bytes reserva `n - 3` posições positivas de 16 bits.
Zero marca uma posição vazia. Ao subtrair a base atual, as referências
anteriores ficam negativas e são descartadas antes da leitura. O mapa padrão de
512 KiB é limpo na primeira reserva e quando falta espaço para a próxima.
Cabem 16 páginas de 4 KiB, quatro de 16 KiB ou uma de 64 KiB por ciclo.
Essa limpeza periódica importa para a latência das chamadas mais lentas.
Entradas menores que quatro bytes dispensam a reserva.

Para processos com pouca memória, compile a biblioteca em um checkout
novo com `make SMALL_FAST_CONTEXT=1`. Quando o limite configurado do
contexto é de até 4096 bytes, os 15 bits superiores do hash localizam
uma entrada no diretório. Os três restantes selecionam uma das oito
raízes. A primeira inserção de cada grupo na página inicializa a folha.
A busca mantém a ordem das correspondências. Consulte o tamanho e o
alinhamento na biblioteca usada em execução. O comando
`make compact-context-test` testa essa configuração. Consulte a
[comparação de desempenho](bench/COMPARISON.md). Em x86-64, o contexto
de 4 KiB passou de 537.800 para 144.592 bytes. No teste de texto, o
tempo de compressão subiu de 20,62 para 31,98 µs. Para páginas com dados
repetidos, caiu de 0,89 para 0,59 µs.

O tamanho retornado inclui metadados, mapa, cadeia e scratch. Consulte sempre
as funções de tamanho e alinhamento, pois esses valores não são constantes de
ABI. O scratch de tokens é zerado após o parsing; quem precisa limpar todo o
armazenamento deve fazê-lo antes de liberá-lo. Detalhes sobre erros, ownership
e limites estão em [INTEGRATION.md](INTEGRATION.md#caller-owned-fast-contexts-development-api).

## Prontidão para o kernel Linux

O novo arquivo `include/vv_page.h` permite escolher entre GPL-2.0-only e
Apache-2.0. [COPYING.page](COPYING.page) delimita a autorização sobre as
contribuições de Cristian Cezar Moisés em outros cinco arquivos. Como a
primeira importação já continha esse código, ainda é preciso verificar
os direitos anteriores à importação antes de distribuir uma adaptação.
O pacote completo continua fora do escopo dessa autorização. Consulte as
[regras de licença do kernel](https://docs.kernel.org/process/license-rules.html).

Também faltam a substituição das dependências de libc/alocação, limites
explícitos para heap e stack e validação por arquitetura/endianness. O encoder
ANS de contexto legado ainda contém uma matriz local de normalização de
128 KiB. Não há integração Kbuild/Kconfig, testes KUnit ou medições reais de
zram/filesystem. O gate escalar é apenas uma etapa de userspace; as regras
para uso de registradores FP/SIMD no kernel são mais restritas, conforme a
[API de ponto flutuante](https://docs.kernel.org/core-api/floating-point.html).

Na configuração padrão, o contexto FAST fornecido pelo chamador mede 537.800
bytes para o limite de entrada de 4 KiB e 722.361 bytes para 64 KiB. No zram do
Linux v7.3-rc1 inspecionado, callbacks de hotplug criam um contexto quando cada
CPU entra online. Todas as CPUs possíveis podem, portanto, receber um contexto
por instância do compressor, mas eles não são pré-alocados apenas porque uma CPU
é possível. Antes do overhead do alocador e dos buffers do próprio zram, o pior
caso de um contexto com perfil de 4 KiB por CPU online consumiria
aproximadamente 4,10 MiB para 8 CPUs, 32,82 MiB para 64 ou 131,30 MiB para 256.
Com o perfil compacto de 4 KiB, os contextos para 64 CPUs ocupariam cerca
de 8,83 MiB antes do custo do alocador. No perfil padrão de 64 KiB,
os valores seriam aproximadamente 5,51, 44,09 e 176,36
MiB. Essas são projeções aritméticas dos tamanhos consultados em userspace, não
medições de alocação no kernel; elas tornam a redução do workspace um requisito
de entrada, não uma otimização para depois.

Uma proposta futura precisa demonstrar benefício numa carga do subsistema,
ter revisão humana, DCO certificado pelo próprio autor humano e atribuição
`Assisted-by` para assistência de IA. Um agente não pode certificar o DCO
em nome do autor. O fluxo usa patches revisáveis para os responsáveis pelo
subsistema, não um push direto para a árvore principal. Consulte
[assistentes de código](https://docs.kernel.org/process/coding-assistants.html)
e [envio de patches](https://docs.kernel.org/process/submitting-patches.html).

Veja [SECURITY.md](SECURITY.md) para o threat model completo e
[INTEGRATION.md](INTEGRATION.md) para recomendações de AEAD, streaming e
multi-thread. A [release v2.65.14](https://git.securityops.com.br/cristiancmoises/vaptvupt-codec/releases/tag/v2.65.14) oferece
`vaptvupt-codec-2.65.14-source.zupt` (fonte da tag assinada) e
`vaptvupt-codec-2.65.14-linux-x86_64.zupt` (CLI escalar estática). Os dois
contêineres Zupt foram empacotados sem criptografia, com `--vv -l 9`.
Valide a assinatura de `SHA256SUMS`, confira o hash do pacote, execute
`zupt test` e extraia com `zupt extract -o DIRETÓRIO ARQUIVO.zupt`. Os
arquivos `.tar.gz` de releases antigas permanecem inalterados.
