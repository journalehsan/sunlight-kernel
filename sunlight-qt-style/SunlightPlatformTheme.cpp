#include "ThemeTokens.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QFont>
#include <QVariant>
#include <qpa/qplatformthemeplugin.h>
#include <qpa/qplatformtheme.h>

namespace {

class SunlightPlatformTheme final : public QPlatformTheme {
public:
    explicit SunlightPlatformTheme(bool dark) : palette_(ThemeTokens::palette(dark))
    {
        font_.setStyleHint(QFont::SansSerif);
        font_.setPixelSize(13);
    }

    const QPalette *palette(Palette type) const override
    {
        return type == SystemPalette ? &palette_ : QPlatformTheme::palette(type);
    }

    const QFont *font(Font type) const override
    {
        return type == SystemFont ? &font_ : QPlatformTheme::font(type);
    }

    QVariant themeHint(ThemeHint hint) const override
    {
        if (hint == StyleNames)
            return QStringList{QStringLiteral("Fusion")};
        return QPlatformTheme::themeHint(hint);
    }

private:
    QPalette palette_;
    QFont font_{QStringLiteral("Inter")};
};

class SunlightPlatformThemePlugin final : public QPlatformThemePlugin {
    Q_OBJECT
    Q_PLUGIN_METADATA(IID QPlatformThemeFactoryInterface_iid FILE "sunlight.json")

public:
    QPlatformTheme *create(const QString &key, const QStringList &) override
    {
        if (key.compare(QStringLiteral("Sunlight"), Qt::CaseInsensitive) != 0)
            return nullptr;

        const auto home = QFile::decodeName(qgetenv("HOME"));
        if (!QDir::isAbsolutePath(home))
            return nullptr;
        const auto path = QDir(home).filePath(QStringLiteral(".theme/sunlight-theme/qt/palette"));
        if (!QFileInfo(path).isFile())
            return nullptr;
        QFile file(path);
        if (!file.open(QIODevice::ReadOnly))
            return nullptr;

        constexpr qint64 maxFileSize = 32;
        const auto contents = file.read(maxFileSize + 1);
        if (contents.size() > maxFileSize)
            return nullptr;
        const auto mode = contents.trimmed();
        if (mode == "dark")
            return new SunlightPlatformTheme(true);
        if (mode == "light")
            return new SunlightPlatformTheme(false);
        return nullptr;
    }
};

}

#include "SunlightPlatformTheme.moc"
