# VODKA v0.9.2 (`alesska-v092`) — Atualizações, Otimizações e Guia de Testes A/B

Este documento registra tudo o que foi preservado do **VODKA `v0.9.2`**, tudo o que já está integrado na nossa build estável (`stable/alesska-v092`), as novas otimizações portadas na branch experimental (`exp/alesska-v092-universal`) pensando em **PCs mais fracos (8 GB VRAM / 16 GB RAM)** e **múltiplos hardwares (AMD RDNA, NVIDIA RTX, 6C/12T)**, os itens mantidos de fora com motivo técnico e o roteiro de testes A/B.

---

## 1. Preservação e Rollback (como nunca perder nada)

Nada do `v0.9.2` oficial nem da nossa build `alesska-v092` foi sobrescrito. Todos os pontos abaixo estão congelados:

| Referência | Tipo | Hash | O que contém |
|---|---|---|---|
| `upstream-v092` | Branch | `330ec304` | VODKA `v0.9.2` oficial + 3 commits pós-release |
| `backup/alesska-v091` | Branch | `4330f6e1` | Snapshot completo da nossa build `v0.9.1` antes do rebase |
| `stable/alesska-v092` | Branch | `ce5db3f2c` | Nossa build `v0.9.2` + todos os ports já testados (estável) |
| `v0.9.2-alesska-stable` | Tag anotada | `ce5db3f2c` | Tag fixa apontando para `stable/alesska-v092` |
| `exp/alesska-v092-universal` | Branch atual | `HEAD` | `stable/alesska-v092` + otimizações 8 GB VRAM / multi-hardware |
| `C:\GTA6\vodka-v092-stable.exe` | Binário | — | Executável release da `stable/alesska-v092` (41.006.080 bytes) para A/B direto sem recompilar |

### Comandos úteis de reversão
```powershell
# Comparar tudo que mudou em relação à estável
git -C C:\GTA6\vodka log --oneline stable/alesska-v092..HEAD

# Reverter apenas UM commit específico (sem perder os outros)
git -C C:\GTA6\vodka revert <hash-do-commit>

# Voltar para a base estável v0.9.2
git -C C:\GTA6\vodka checkout stable/alesska-v092

# Voltar para o VODKA v0.9.2 oficial puro
git -C C:\GTA6\vodka checkout upstream-v092
```

> **Nota:** A pasta `C:\GTA6\vodka\xess\` contém DLLs de runtime e nunca é commitada nem apagada.

---

## 2. Tudo que `v0.9.2` + `stable/alesska-v092` já incluem

### Base oficial VODKA `v0.9.2` (já traz otimizações modernas)
- **Memória / VRAM:**
  - `CardPressure` v2 (`FgReserve`, `Margin`, `Sustained`, `OverBudget`, `lowered_emergency` e decaimento automático de `bounces`).
  - `texheap::select_block_size` já reduz o bloco para `BLOCK_COMPACT` (32 MiB) em placas `< 10 GiB` (8 GB VRAM).
  - `dstorage/store.rs` já detecta hosts com `<= 16 GiB` de RAM e interrompe crescimento do cache zlib (`LARP_DSTORAGE_ZLIB_ROTATE`).
  - `drivercache.rs` (trim/warm automático do cache NVIDIA DXCache em Windows nativo).
  - `heapfeed.rs` `trim_unlocked` & `WRITER_WAITERS` e `mips/maintenance.rs` `COMPACT_MOST_REFUSED`.
- **GPU / Shaders / RT:**
  - 11 dos 15 shaders RDNA do `vodka-rdna` já integrados em `shaders/replace/` (`2dc364df`, `34fb51b8`, `f0c91b4d`, `940c2635`, `456f02b5`, `2d0cace6`, `e732a8b4`, `25ebc920`, `1d7b3021`, `23f70fe3`, `72c739b6` + `tiled_light_rect.hlsli`).
  - `LARP_PLACE_VALUES`, `nonuniform.rs`, `local_lane_masks_for` (RDNA2 `#4113`), `lds_bytes.rs` (TemporalResolve).
  - `LARP_RT_SCOPED_BARRIERS` (`crates/larp-gpu/src/rt.rs:7768`).
- **CPU / Input:**
  - `apps/larp/src/subrender.rs` já aloca **6 workers** de gravação em CPUs 6C/12T (ativando o detour `run_phases` e o split de iluminação; override com `LARP_SUBRENDER_WORKERS=8`).
  - `menu_chord` (`View + Menu`), `LARP_NO_LETTERBOX`.

### Patches locais `alesska` preservados
- Containers `VODKAPAK` com compressão LZ4 para caches de shader/pipeline.
- `WddmSpillGuard` proativo (`cardmem.rs`) e 16384 stripes de view locks.
- `LARP_CCD_SPLIT=1` (split simétrico dual-CCD para Ryzen 12T/CCD).
- 8 módulos `larp-recomp` (opt-in, vinculados apenas em `apps/larp/Cargo.toml`).
- `large_pages.rs`, `joinwake.rs`, `directslab.rs`, `HeapPassGate`, warm upload spares, alinhamento 4 KiB para pequenas cópias na card.
- Herança de prioridade em `thin.rs`, proteção `dstorage`, guardas em `wcdemand` VEH.
- Áudio: `Block::inputs` em 64 stripes e cache de voice ring.
- Split de `phase=78` RT BVH em 2 workers de subrender (opt-in).
- Input: pedal de bicicleta com `W`, carretel de pesca com mouse.

### Melhorias integradas em `alesska-v092` (já na `stable/alesska-v092`)
- **Menu F10 / Overlay:** tema **Sunset**, fonte **Outfit**, botões em pílula (`VODKA`), confirmação antes de trocar upscaler, botão **Quit** com diálogo de confirmação (`LARP_MENU_QUIT`), linha Store no menu de pausa convertida em **VODKA Menu** (`LARP_NO_PAUSE_VODKA_MENU`, com `larp_seh_call`), stats opcionais na barra de título (`LARP_WINDOW_STATS`).
- **Controles:** tecla dedicada para **Nitro** com hold, **AimAssist** ao vivo (`off` / `auto (M&K)` / `stock`, `LARP_AIM_ASSIST`), mira mouse 1:1 + escala de sensibilidade **ADS**, `vodka_input_capture_epoch` exposto para mods.
- **Visual / Shaders:** fix de tiles escuros nas sombras RT de lâmpadas acima de Low, suavização de sombras de lâmpadas (`LARP_SHADOW_SMOOTHING`), `CLASS_CONE_MUL` desligado por padrão.
- **Performance / Memória:** `emptypages.rs` (libera memória vazia do jogo da RAM sob pressão), varredura rápida de shaders em `prepare.rs` + `disable_ecoqos`, AVX2 detile 64 KiB (com guarda para texturas 3D thick), `for_each_readback_writes` sem clone, `LARP_PIPELINE_CLAIM_DIRECT`, fix `#1071` (`device.rs`).

---

## 3. Novas Otimizações na `exp/alesska-v092-universal` (8 GB VRAM, PCs Fracos e Multi-Hardware)

Todos os commits abaixo são **atômicos**, **reversíveis** (`git revert <hash>`) e controlados por variáveis de ambiente registradas em `RUNTIME_ONLY` (ou seja, **não invalidam cache de shaders** no teste A/B).

| Commit | Origem | Público-alvo | Variável de Ambiente | Padrão | O que melhora / O que observar |
|---|---|---|---|---|---|
| `f8d2252b1` | `lmb` PR #146 | **8 GB VRAM** | `LARP_POOLHEAP_REUSE` | `1` (ON) | Reaproveita heaps ociosos de layouts substituídos do alias pool (em vez de criar um heap novo em paralelo e o Windows jogar em RAM). Corrige queda para **3–5 FPS** após mudar configurações gráficas em placas de 8 GB. |
| `dbe75d71f` | `vodka-rdna` PR #26 | **8 GB VRAM** e 4K | *(comportamento base; `cardmem`/`shim.cpp`/`texheap`/`pager`)* | `ON` | (1) `grow_room()` verifica o tamanho real do bloco do **pool escolhido** (8/16 MiB) em vez de 32/128 MiB para texturas pequenas. (2) `XLARGE_MOST` 16 → 32 MiB mantém chains 4K BC7 no pool. (3) `pager::elastic_next` pausa o shrink calmo enquanto `pressure_level() > 0` para não travar a 99% de ocupação. |
| `8ae0350b4` | `vodka-rdna` PR #23 | **8 GB VRAM** (qualidade) | `LARP_NEAR_BAND_FLOOR` | `0` (OFF) | Opt-in: sob pressão máxima (`MOST_PRESSURE`), mantém 1 nível extra de nitidez nas texturas mais próximas (`band == 3`, drop 1 em vez de 2). Testar se reduz textura borrada sem causar spill/stutter. |
| `d26109c74` | `lmb` PR #149 | **NVIDIA RTX 30** | `LARP_ONE_QUEUE` | `auto` (ON em RTX 30, OFF no resto) | Em GeForce RTX 30 (Windows nativo), usa 1 fila de host por padrão (+~5% FPS medido na 3060 Ti). Aceita `0` (força 2 filas) ou `1` (força 1 fila) em qualquer GPU. |
| `cbb5b3c9b` | `lmb` PR #126 | **NVIDIA RTX** (Reflex / Streamline) | `LARP_REFLEX_MIN_QUEUE` | `1` (ON) | Ativa `bUseMinQueueTime` no Reflex (com fallback automático se o driver recusar e reaplicação pós-Streamline). Reduz ociosidade da GPU quando há múltiplas submissões por frame. |
| `dabbf4381` | `lmb` PR #148 | **NVIDIA RTX** (Ray Reconstruction) | *(fix HLSL em `rrraw/layers.rs`)* | `ON` | Limita raios refletidos muito brilhantes (`> 48.0`) em vez de descartá-los para `0.0`, preservando o centro dos reflexos de sol em vidros e água. |
| `4e302940b` | `vodka-rdna` PR #7 | **Todos (CPU / Streaming)** | `LARP_TEXHEAP_FAST_PLACE` / `LARP_OPT_VIEW_MIRROR` | `1` (ON) / `1` (ON) | (1) `d3d12ma/shim.cpp`: shard do lock global em `pool_locks[5]` + `pool_taken[5]` (preservando `revision[5]`). (2) `LARP_TEXHEAP_FAST_PLACE`: tenta alocar em blocos existentes antes de tocar em `grow_room()`/`GetBudget`. (3) `LARP_OPT_VIEW_MIRROR`: ligado por padrão. |

---

## 4. Itens Mantidos de Fora Intencionalmente (e Por Quê)

### A. Já presentes ou superados nativamente no `v0.9.2` (não re-portar)
- `LARP_PLACE_VALUES`, `nonuniform.rs`, `local_lane_masks_for` (RDNA2), `lds_bytes.rs`, `LARP_NO_LETTERBOX`, `menu_chord`, `drivercache.rs`, `trim_unlocked` / `WRITER_WAITERS`, `COMPACT_MOST_REFUSED`.
- `lmb` PR #125 (6C/12T): `v0.9.2` já usa 6 workers em 12T (liga `run_phases` e lighting split sem oversubscription; se quiser testar 8 workers, basta `LARP_SUBRENDER_WORKERS=8`).
- `vodka-rdna` PR #1 (parte `RDNA_OPT` de 11 shaders): já está em `shaders/replace/` do `v0.9.2` — inclusive com versões mais recentes (ex.: `456f02b52910aabc.pixel.hlsl` tem 13 KB no `v0.9.2` vs 10 KB no `vodka-rdna`).
- `vodka-rdna` PR #26 (parte `Pressure` e `select_block_size`): o `CardPressure` v2 e o gate `< 10 GiB` do `v0.9.2` já são mais completos.
- `LARP_RT_SCOPED_BARRIERS`: já existe em `crates/larp-gpu/src/rt.rs:7768`.
- `dstorage/store.rs` em `<= 16 GiB` RAM: já possui política nativa para evitar estourar RAM.

### B. Mantidos de fora por bug conhecido ou divergência estrutural profunda com o `v0.9.2`
Forçar 3-way merge nestes PRs exigiria reescrever subsistemas inteiros já refatorados no `v0.9.2` e traria alto risco de regressão silenciosa:
- **`vodka-rdna` PR #11 (`LARP_RT_DEFER_COALESCE`)**: bug conhecido onde objetos desaparecem momentaneamente no ray tracing + conflito pesado em `rt.rs` e `thin.rs`.
- **`vodka-rdna` PR #1 (4 shaders `STRAND_SIM` `[WaveSize(64)]`)**: exclusivo para RDNA4 Wave64; exige `guarded.rs` + refatoração de `shader_replace.rs`/`indirect.rs`/`draw.rs` (`dispatch_x_divisor`).
- **`vodka-rdna` PR #2, #4, #5 (`LARP_DEFER_FSR`), #6, #8, #9 (`mip_early.rs`), #10, #27 (`detile 16 MiB`), #28 (`dstorage`)**: todos apresentaram conflitos em 100% dos arquivos principais contra o `v0.9.2` (ex.: `host.rs`, `mips.rs`, `allocators.rs`, `sparse.rs`, `fsr.rs`, `dstorage.rs`). Podem ser re-avaliados individualmente se o upstream portar para a base `0.9.2+`.
- **`larpcity` #1009 (COPY-fence retire), #1063 (scoped RT barriers), #1088 (barrier compiler)**: conflitos em todos os arquivos core (`staging.rs`, `barriers.rs`, `draw.rs`, `host.rs`, `rt.rs`) e ausência de `tests/pipeline_sources.rs` / `docs/environment-variables.md`.
- **`lmb` PR #140 (`Select` tap)**: `gameinput/overlay.rs` não existe no `v0.9.2`.
- **`lmb` PR #141 (`rrraw/energy.rs`), #142 (`RAW_SHARE_OVER`), #143 (`rrraw/guides/kept.rs`), #147 (`view_of_record`/`uber_source`)**: estruturas internas de `rrraw/` e `draw.rs` divergem do `v0.9.2`.

---

## 5. Roteiro Prático de Testes A/B

Use o `C:\GTA6\Play-Vodka-PerfTest.cmd` e compare os resultados em `C:\GTA6\perf-test.log`. Faça cada teste no **mesmo local/cenário** (ex.: rua movimentada + troca de câmera) por ~2–3 minutos.

### Passo 1 — Baseline (Estável vs Experimental padrão)
1. Rodar com `C:\GTA6\vodka-v092-stable.exe` e anotar: FPS médio, 1% low, P99 frametime, VRAM usada, RAM commit.
2. Rodar com `C:\GTA6\vodka\target\release\vodka.exe` (todas as variáveis no padrão) e comparar os mesmos números.

### Passo 2 — Perfil PC Fraco / 8 GB VRAM + 16 GB RAM
*(No seu PC de 16 GB, dá para validar comportamento funcional e ausência de regressão; peça a um testador com placa de 8 GB para medir o ganho de VRAM/FPS).*
```powershell
$env:LARP_POOLHEAP_REUSE="1"
$env:LARP_TEXHEAP_FAST_PLACE="1"
$env:LARP_OPT_VIEW_MIRROR="1"
# Testar 0 vs 1 depois que a pressão de VRAM subir:
$env:LARP_NEAR_BAND_FLOOR="0"
# Opcional para 16 GB RAM:
$env:LARP_DSTORAGE_ZLIB_ROTATE="0"
```
- **Teste chave em 8 GB:** abrir o jogo, mudar uma opção gráfica (ex.: texturas/sombras/upscaler) e verificar se o jogo **NÃO** trava em 3–5 FPS após aplicar.
- Comparar `LARP_POOLHEAP_REUSE=1` vs `0`.
- Comparar `LARP_NEAR_BAND_FLOOR=0` vs `1` (qualidade de texturas próximas vs micro-stutter/VRAM).

### Passo 3 — Perfil AMD RDNA (seu setup RX 6800 XT + dual-CCD)
```powershell
$env:LARP_CCD_SPLIT="1"
$env:LARP_ASYNC_COMPUTE="1"
$env:LARP_TEXHEAP_FAST_PLACE="1"
$env:LARP_OPT_VIEW_MIRROR="1"
# Opcional A/B (já existia no v0.9.2):
$env:LARP_RT_SCOPED_BARRIERS="1"
# Opcional para 6C/12T testar 6 (padrão) vs 8:
# $env:LARP_SUBRENDER_WORKERS="8"
```
- Testar `LARP_TEXHEAP_FAST_PLACE=1` vs `0`.
- Testar `LARP_OPT_VIEW_MIRROR=1` vs `0`.
- Testar `LARP_RT_SCOPED_BARRIERS=1` vs `0` (conferir artefatos de sombra/RT).

### Passo 4 — Perfil NVIDIA RTX (30 / 40 / 50)
```powershell
# RTX 30 usa 1 fila automaticamente; testar 0 vs 1 para comparar:
$env:LARP_ONE_QUEUE="1"
# Testar 1 (padrão) vs 0 em ruas cheias:
$env:LARP_REFLEX_MIN_QUEUE="1"
```
- Verificar reflexos de sol em **vidro e água** com Ray Reconstruction ligado (fix PR #148: o centro do reflexo não deve ficar preto).

### Checklist de aprovação antes de distribuir
- [ ] FPS médio igual ou maior que `vodka-v092-stable.exe`
- [ ] 1% low e P99 frametime sem piora/stutters novos
- [ ] Trocar opções gráficas em jogo no menu F10 não cai para 3–5 FPS (8 GB VRAM)
- [ ] Texturas próximas/distantes sem pop-in anômalo ou texturas 3D corrompidas
- [ ] Sombras RT de lâmpadas, reflexos em vidro/água e aim assist funcionando normalmente
- [ ] RAM commit estável após 15–20 min de jogo em 16 GB RAM
- [ ] Logs sem erros novos de `CreateHeap`, `D3D12MA`, `device removed` ou `Reflex`
