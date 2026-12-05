#include <QApplication>
#include <QLabel>
#include <QLineEdit>
#include <QKeyEvent>
#include <QMouseEvent>
#include <QResizeEvent>
#include <QPushButton>
#include <QVBoxLayout>
#include <QWidget>
#include <cstdio>

class Events : public QObject {
    bool eventFilter(QObject *object, QEvent *event) override {
        switch (event->type()) {
        case QEvent::KeyPress:
        case QEvent::KeyRelease: {
            const auto *key = static_cast<QKeyEvent *>(event);
            std::fprintf(stderr, "qt-input %s event=%d key=%d modifiers=%x scan=%u\n",
                         object->objectName().toUtf8().constData(), int(event->type()),
                         key->key(), unsigned(key->modifiers()), key->nativeScanCode());
            break;
        }
        case QEvent::MouseMove:
        case QEvent::MouseButtonPress:
        case QEvent::MouseButtonRelease: {
            const auto *mouse = static_cast<QMouseEvent *>(event);
            std::fprintf(stderr, "qt-input %s event=%d pos=%.2f,%.2f button=%d\n",
                         object->objectName().toUtf8().constData(), int(event->type()),
                         mouse->position().x(), mouse->position().y(), int(mouse->button()));
            break;
        }
        case QEvent::FocusIn:
        case QEvent::FocusOut:
        case QEvent::Close:
            std::fprintf(stderr, "qt-lifecycle %s event=%d\n",
                         object->objectName().toUtf8().constData(), int(event->type()));
            break;
        case QEvent::Resize: {
            const auto size = static_cast<QResizeEvent *>(event)->size();
            std::fprintf(stderr, "qt-resize %s size=%dx%d\n",
                         object->objectName().toUtf8().constData(), size.width(), size.height());
            break;
        }
        case QEvent::Expose:
        case QEvent::Paint:
        case QEvent::UpdateRequest:
        case QEvent::Show:
            std::fprintf(stderr, "qt-frame %s event=%d\n",
                         object->metaObject()->className(), int(event->type()));
            break;
        default:
            break;
        }
        return false;
    }
};

int main(int argc, char **argv) {
    QApplication app(argc, argv);
    Events events;
    app.installEventFilter(&events);
    QWidget window;
    window.setObjectName("window");
    window.setMouseTracking(true);
    QVBoxLayout layout(&window);
    QLabel label("Qt first frame");
    QPushButton button("Change label");
    button.setObjectName("button");
    button.setMouseTracking(true);
    QLineEdit field;
    field.setObjectName("field");
    field.setPlaceholderText("Type here");
    field.setMouseTracking(true);
    layout.addWidget(&label);
    layout.addWidget(&field);
    layout.addWidget(&button);
    QObject::connect(&button, &QPushButton::clicked, &label,
                     [&label] { label.setText("Button clicked"); });
    QObject::connect(&field, &QLineEdit::textChanged, &field,
                     [](const QString &text) {
                         std::fprintf(stderr, "qt-input text=%s\n", text.toUtf8().constData());
                     });
    window.show();
    const int status = app.exec();
    std::fprintf(stderr, "qt-lifecycle event loop exit=%d\n", status);
    return status;
}
