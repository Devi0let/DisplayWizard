<p align="center">
  <img src="media/displaywizard.png" width="88" height="88" alt="Иконка DisplayWizard">
</p>

<h1 align="center">DisplayWizard</h1>

<p align="center">Переключайте раскладки мониторов в Windows из трея или по глобальной горячей клавише.</p>

<p align="center">
  <a href="https://github.com/Devi0let/DisplayWizard/releases/latest">⬇ Скачать</a> ·
  <a href="#скриншоты">🖼 Скриншоты</a> ·
  <a href="https://github.com/Devi0let/DisplayWizard/issues/new/choose">💬 Обратная связь</a> ·
  <a href="README.md">🇬🇧 English</a>
</p>

Сохраните отдельный профиль для работы, игры или одного экрана. Профиль запоминает, какие мониторы включены, как они расположены, какой из них основной, а также разрешение, частоту и состояние HDR.

## Скриншоты

### Переключение из трея

Нажмите на значок DisplayWizard в трее и выберите профиль, чтобы применить его.

[![Меню DisplayWizard в системном трее с тремя профилями мониторов](media/tray-ru.png)](media/tray-ru.png)

### Сохранённые профили

[![Список профилей DisplayWizard с тремя раскладками](media/profiles-ru.png)](media/profiles-ru.png)

### Редактор раскладки

[![Три монитора и настройки разрешения, частоты, HDR и координат X/Y](media/editor-ru.png)](media/editor-ru.png)

## ⬇ Установка

Скачайте пакет для **64-разрядной Windows** в разделе [Releases](https://github.com/Devi0let/DisplayWizard/releases/latest).

| Пакет | Как запустить |
| --- | --- |
| **Установщик** · `DisplayWizard-1.0.0-setup.exe` | Запустите установщик. Он добавит ярлык в меню «Пуск» и предложит автозапуск. |
| **Портативная версия** · `DisplayWizard-1.0.0-portable.zip` | Распакуйте архив и откройте `DisplayWizard.exe`. |

## 🎛 Первый профиль

1. Настройте экраны в Windows и нажмите **Сохранить текущую раскладку** в DisplayWizard.
2. Откройте редактор профиля. Здесь можно изменить параметры экранов, перетащить их на схеме и назначить горячую клавишу.
3. Применяйте профиль через значок в трее или горячую клавишу. Правый клик по профилю в трее открывает редактор.

Портативная версия по умолчанию хранит `config.toml` рядом с `DisplayWizard.exe`. Установленная версия использует `%APPDATA%\DisplayWizard\config.toml`. В настройках можно указать папку с существующей конфигурацией.

Ключ `--tray` запускает программу в трее. Справку по командной строке открывает команда `.\tools\DisplayWizard-cli.exe --help`.

## 💬 Обратная связь

[Сообщите об ошибке или предложите улучшение](https://github.com/Devi0let/DisplayWizard/issues/new/choose) в разделе Issues.

## 🛠 Сборка

На Windows с Rust 1.95 или новее выполните `cargo build --release --locked`. Исполняемые файлы появятся в `target/release`.

Команда `pwsh -File installer/package-release.ps1` соберёт портативный архив в `dist`. Для сборки установщика передайте путь к `ISCC.exe` через параметр `-Iscc`. Тег версии, например `v1.0.0`, запускает сборку черновика релиза через GitHub Actions.
