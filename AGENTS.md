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
- **Ядро / DSP:** чистый Rust (`crates/monk-core`), без зависимостей от `tauri`, `cpal`, `rusqlite`.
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
