use iced::widget::{column, container, operation, text, text_input};
use iced::{Element, Length, Size, Task};

struct App {
    value: String,
}

#[derive(Debug, Clone)]
enum Message {
    Input(String),
}

impl App {
    fn new() -> (Self, Task<Message>) {
        (
            Self {
                value: String::new(),
            },
            operation::focus("smoke-input"),
        )
    }

    fn title(&self) -> String {
        "iced 中文输入冒烟".to_owned()
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Input(value) => {
                self.value = value;
                let _ = std::fs::write("/tmp/smoke-iced-value.txt", &self.value);
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        container(
            column![
                text("原生 Rust 界面冒烟：你好，世界").size(20),
                text_input("请用拼音输入法输入中文", &self.value)
                    .id("smoke-input")
                    .on_input(Message::Input)
                    .padding(10)
                    .size(18),
                text(format!("当前内容：{}", self.value)).size(16),
            ]
            .spacing(16)
            .padding(24),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }
}

fn main() -> iced::Result {
    iced::application(App::new, App::update, App::view)
        .title(App::title)
        .window_size(Size::new(640.0, 240.0))
        .run()
}
