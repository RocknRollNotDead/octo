# [Unknown Artist] вместо имени из тегов

## Нужно от пользователя
Пример файла (или вывод его тегов) и скриншот, где видно Unknown.

## Где смотреть
- `crates/octo-library/src/derive/media_file.rs`: Unknown ставится, когда исполнитель в тегах не найден.
- `crates/octo-library/src/ids.rs`, `crates/octo-media/src/tags/kept_identity.rs`: константы.
- `crates/octo-library/src/extract/formats/`: разбор тегов по форматам.

Причина пока не установлена.
