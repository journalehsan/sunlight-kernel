#include <QApplication>
#include <QLabel>
#include <QStyle>

#include <cstdio>

int main(int argc, char **argv)
{
    QApplication app(argc, argv);
    const auto style = app.style()->objectName();
    const auto args = app.arguments();
    if (args.contains(QStringLiteral("--overrides"))) {
        QPalette palette;
        palette.setColor(QPalette::Window, QColor("#345678"));
        app.setPalette(palette);
        QFont font = app.font();
        font.setPixelSize(21);
        app.setFont(font);
        app.setStyleSheet(QStringLiteral("QLabel { color: #123456; }"));
    }
    QLabel label(QStringLiteral("Theme probe"));
    label.ensurePolished();
    std::printf("%s %s %d %s %s %s\n",
                qPrintable(app.palette().color(QPalette::Window).name()),
                qPrintable(app.palette().color(QPalette::Base).name()),
                app.font().pixelSize(),
                qPrintable(label.palette().color(QPalette::WindowText).name()),
                qPrintable(style),
                qPrintable(app.palette().color(QPalette::Text).name()));
}
