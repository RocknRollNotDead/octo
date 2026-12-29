# [Unknown Artist] вместо имени из тегов

## Нужно от пользователя
Пример файла (или вывод его тегов) и скриншот, где видно Unknown.

## Где смотреть
- `crates/octo-library/src/derive/media_file.rs`: Unknown ставится, когда исполнитель в тегах не найден.
- `crates/octo-library/src/ids.rs`, `crates/octo-media/src/tags/kept_identity.rs`: константы.
- `crates/octo-library/src/extract/formats/`: разбор тегов по форматам.

Причина пока не установлена.

## Статус
Ветка `feat/unknown-artist` (поверх `feat/mojibake-cp1251`). Настройка `OwnLibrary.NameFromPath`,
по умолчанию выключена, работает только в режиме Octo: `crates/octo-library/src/derive/path_names.rs`.
Тесты и clippy `octo-library` прошли; крейт `octo` и дашборд не проверены.
