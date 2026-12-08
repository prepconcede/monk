## Monk v0.1.1 — Стабильная задержка на Windows WASAPI и расширенная диагностика

### Исправления
- **Стабильная задержка между запусками на Windows WASAPI (`shiba-audio`):** отключена ложная поправка `stream_offset` на Windows WASAPI Shared, которая ранее могла вносить случайные скачки `±1..20 мс` между тейками и калибровками из-за пробуждения коллбэков (на macOS CoreAudio сохранена аппаратная привязка `StreamInstant`).

### Улучшения
- **Общее аудио/DSP-ядро `shiba-audio`:** унифицированы калибровки (Loopback, Live-тюнер, Tap), `VoiceEngine` и диагностика потоков с Bonk.
- **Расширенные диагностические логи (`monk.log`):**
  - В `audio_diag` добавлены времена первых 3 коллбэков `cb=[t1, t2, t3]ms`, `wall_offset` и `cpal_offset` рядом со `stream_offset`.
  - По окончании тейка и тюнера пишется компактная сводка `take_done` / `tuner_done` с `mean_delta`, `std`/`jitter`, `effective` и вычисленной реальной аппаратной задержкой `implied_raw`.

### Скачивание и запуск
- **Windows:** `Monk-win64.exe` — автономный portable-бинарник, установка не требуется.
- **macOS:** `Monk_0.1.1_aarch64.dmg` (Apple Silicon M1–M4) или `Monk_0.1.1_x64.dmg` (Intel).
  - *Первый запуск на Mac (без Apple Developer подписи):* перетащите `Monk.app` в `Applications` и выполните один раз `xattr -cr /Applications/Monk.app`.
