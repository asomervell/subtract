mod app;
mod cosmic_io;

fn main() -> cosmic::iced::Result {
    let settings = cosmic::app::Settings::default()
        .size(cosmic::iced::Size::new(920.0, 680.0))
        .size_limits(
            cosmic::iced::Limits::NONE
                .min_width(520.0)
                .min_height(400.0),
        );

    cosmic::app::run::<app::SubtractSettings>(settings, ())
}
