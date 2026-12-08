# AGENTS.md — Инструкция для ИИ-агентов проекта Monk

Этот файл хранит полный контекст проекта **Monk** (MIDI Drum Lock-In Trainer) — независимого приложения для тренировки попадания в реальные барабанные MIDI-партии.

---

## 1. Назначение проекта

- **Пользователь:** гитарист (8-струнная гитара `EAEADGBE`, REAPER + Neural DSP / Addictive Drums 2 / Superior Drummer 3).
- **Задача:** загрузить MIDI-файл барабанов (`.mid`), выбрать целевые дорожки (Kick, Snare, Kick+Snare и др.), настроить метроном и A–B луп по тактам, сыграть под барабаны и получить точный миллисекундный разбор попаданий ("lock-in") + задел под анализ динамики.
- **Брендинг:** сиба-ину буддистский монах (**Monk**) — спокойный, сфокусированный UI без аркадной геймификации.
- **Независимость:** полностью отдельный репозиторий от Bonk (`C:\Users\ivank\Ai\Projects\Monk`).

---

## 2. Стек и структура

- **Оболочка:** Tauri v2 (Windows Desktop / macOS).
- **Общее аудио/DSP-ядро:** [`shiba-audio`](https://github.com/prepconcede/shiba-audio.git) (локально `C:\Users\ivank\Ai\Projects\shiba-audio`), используется совместно с проектом **Bonk**:
  - `shiba-dsp` — чистый Rust (`transient` с `attack_peak_db`/`short_rms_db`, `VoiceEngine`, `score_live_window`, математика калибровок).
  - `shiba-audio` — `cpal`-слой (`StreamSyncState` с отключённым ложным `stream_offset` на Windows WASAPI Shared и аппаратным `StreamInstant` на macOS CoreAudio из Bonk `v0.6.6`, расширенная диагностика `audio_diag` с `cb=[t1,t2,t3]ms` и `tuner_done`, `list_audio_devices`, `build_input/output_stream`, VU-монитор и полные потоки Loopback / Tap / Live-тюнера калибровки).
  - Локальный `.cargo/config.toml` (в `.gitignore`) патчит `shiba-audio` на `../shiba-audio/crates/...` для мгновенного синка правок между Bonk и Monk; перед пушем/релизом изменения нужно запушить в `shiba-audio`.
- **Ядро / DSP:** чистый Rust (`crates/monk-core`), без зависимостей от `tauri`, `cpal`, `rusqlite` (реэкспортирует `shiba-dsp`).
- **MIDI:** `midly` (SMF Type 0/1, полный Tempo Map + Time Signatures, пресеты Addictive Drums 2 / Superior Drummer 3 / GM).
- **Аудио:** `cpal` (WASAPI на Windows с фиксом `StreamInstant` / `OutputStreamTimestamp`, CoreAudio на macOS), встроенный zero-alloc WAV-сэмплер барабанов + `VoiceEngine` метронома.
- **БД:** `rusqlite` (`bundled`, `monk.db`).
- **Фронтенд:** React 18 + TypeScript + Vite 6.

---

## 3. Инварианты

1. `monk-core` остаётся чистым Rust-крейтом (никаких OS/UI/SQLite зависимостей).
2. Без программного мониторинга гитары (только воспроизведение барабанов/клика и запись входа).
3. Детерминированный DSP-детектор (`HPF 350 Гц` -> `STFT Spectral Flux` -> `rising-edge refinement`), с сохранением метрик динамики (`attack_peak_db`, `short_rms_db`, `flux_strength`) на каждый удар.
4. Sample-accurate микшер барабанов и метронома в аудио-коллбэке `cpal`.
5. Всегда использовать кавычки `""` вместо `«»`.

---

## 4. Команды разработки

Рабочая папка: `C:\Users\ivank\Ai\Projects\Monk`.

- `npm run tauri dev` — запуск в dev-режиме
- `npm run build` — проверка TypeScript и сборка Vite
- `cargo test -p monk-core` — юнит-тесты MIDI, сэмплера, DSP и анализатора
- `cargo build --manifest-path src-tauri/Cargo.toml` — сборка Rust-бэкенда
