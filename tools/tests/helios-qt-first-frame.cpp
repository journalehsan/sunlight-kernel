#include <QApplication>
#include <QLabel>
#include <QPushButton>
#include <QVBoxLayout>
#include <QWidget>
#include <cstdio>

class Events : public QObject {
    bool eventFilter(QObject *object, QEvent *event) override {
        switch (event->type()) {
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
    QVBoxLayout layout(&window);
    QLabel label("Qt first frame");
    QPushButton button("Change label");
    layout.addWidget(&label);
    layout.addWidget(&button);
    QObject::connect(&button, &QPushButton::clicked, &label,
                     [&label] { label.setText("Button clicked"); });
    window.show();
    return app.exec();
}
