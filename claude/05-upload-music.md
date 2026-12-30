# Загрузка файлов, zip и папок (раздел «Add music»)

Ветка: `feat/upload-music` от свежего `main`. Сначала убедись, что `feat/add-music-player` влита в `main`:
раздел создан в ней.

## Что нужно пользователю
В веб-плеере, в том же окне «Add music», где импорт по ссылке:
- загрузить один или несколько аудиофайлов (mp3, flac и др.);
- загрузить zip или целую папку, структура папок сохраняется.

Всё ложится в папку музыки и сканируется. Существующие файлы не перезаписываются (показать, что
пропущено). Только веб-плеер (с телефона через браузер): в Subsonic загрузки нет.

## Где что лежит
Раздел «Add music» теперь в веб-плеере (не в панели админа) и открыт любому вошедшему.
- Сервер: `crates/octo/src/controllers/subsonic/add_music.rs` (`/rest/octoAddMusicLookup`,
  `/rest/octoAddMusicLink`, только режим Octo); `add_music_names.rs` на std, тест `rustc --test`.
- Папка музыки: `state.navidrome_song_path_resolver.music_root()`; после записи
  `state.own_library.scan(false)`. Имя как часть пути: функция `part`.
- Плеер: `wwwroot/player/add-music.js` (окно `<dialog>`), кнопки `[data-add-music]` в
  `index.html`, стили `.am-*` в `player.css`, файл в списке `sw.js`.
- Тесты плеера: `node --test wwwroot/player/tests/*.test.mjs`. Они закрепляют имя кэша в `sw.js`
  и запрещают внешние адреса в скриптах.
- Загрузку файлов делать новым маршрутом с большим телом: пример в `controllers/admin/backup.rs`
  (`DefaultBodyLimit`).

## На что обратить внимание
- Zip: пути с `..` и абсолютные пути, ссылки, ограничение распакованного размера и числа файлов,
  брать только аудио и обложки. Имена в архивах из Windows часто в cp866, а не в UTF-8.
- Писать во временный файл вне папки музыки или со скрытым именем, потом переименовывать, чтобы
  сканер не подхватил недописанное. Файлы большие: не держать целиком в памяти.
- Песни без тегов называет настройка `OwnLibrary.NameFromPath`
  (`crates/octo-library/src/derive/path_names.rs`).

## Как собирать и проверять
- Пользователь на Windows 10 без cargo: отдавать zip с изменёнными файлами (пути от корня) и
  команды PowerShell. Отвечать по-русски.
- `Fork image` запускается на PR в `main` и по кнопке, остальное только по кнопке. PR в `main` форка `RocknRollNotDead/octo`.
- `Fork image` пушит `ghcr.io/rocknrollnotdead/octo-local:latest` (около 20 минут), потом у
  пользователя `docker compose pull octo` и `docker compose up -d`. `CI` около часа.
  `Docker Build & Push` отключён.
- Octo стоит в режиме `Octo` (своя библиотека).
- Rust 1.99 в контейнере можно распаковать из conda-forge (`rust` и `rust-std`). Крейт
  `octo-library` собирается и тестируется; крейт `octo` не помещается в 3 ГБ памяти, его проверяет
  только `CI`. Shim (`yt-dlp-shim`) берётся готовым образом: его правки в наш образ не попадают.
