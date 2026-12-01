use crate::ui::app::AstraioApp;
use crate::ui::message::{Message, Protocol, View};
use crate::ui::theme;
use iced::{
    widget::{
        button, column, container, pick_list, responsive, row, rule, scrollable, stack, text,
        tooltip,
    },
    Alignment, Element, Length,
};
use iced_fonts::lucide;

pub(super) const REQUEST_TABS_SCROLL: &str = "request-tabs";

impl AstraioApp {
    fn create_toolbar(&self) -> Element<'_, Message> {
        let active_request = &self.request_tabs[self.active_request_tab_index];
        let brand = row![
            iced::widget::image(active_request.logo_handle.clone())
                .width(24)
                .height(24),
            text("Astraio").size(15).font(theme::heading_font()),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let protocol = pick_list(
            &Protocol::ALL[..],
            Some(self.active_protocol),
            Message::SelectProtocol,
        )
        .text_size(13)
        .padding([7, 10])
        .style(theme::picker);

        let history = button(
            row![lucide::history().size(14), text("History").size(13)]
                .spacing(6)
                .align_y(Alignment::Center),
        )
        .padding([7, 9])
        .style(theme::selectable_button(self.show_history))
        .on_press(Message::ToggleHistory);

        let collections = button(
            row![lucide::folder().size(14), text("Collections").size(13)]
                .spacing(6)
                .align_y(Alignment::Center),
        )
        .padding([7, 9])
        .style(theme::selectable_button(self.show_collections))
        .on_press(Message::ToggleCollections);

        let mut navigation = row![brand, protocol, history, collections].spacing(8);
        if self.show_ai_button {
            let ai_active = self.active_protocol == Protocol::Ai;
            navigation = navigation.push(
                button(
                    row![lucide::sparkles().size(14), text("AI").size(13)]
                        .spacing(6)
                        .align_y(Alignment::Center),
                )
                .padding([7, 9])
                .style(theme::selectable_button(ai_active))
                .on_press(Message::SelectProtocol(if ai_active {
                    Protocol::Http
                } else {
                    Protocol::Ai
                })),
            );
        }

        let env_selector = pick_list(
            &self.environments[..],
            self.active_environment.as_ref(),
            |env| Message::SelectEnvironment(env.id),
        )
        .placeholder("No environment")
        .text_size(13)
        .width(150)
        .padding([7, 10])
        .style(theme::picker);

        let theme_icon = if self.dark_mode {
            lucide::sun()
        } else {
            lucide::moon()
        };
        let theme_control = tooltip(
            button(theme_icon.size(15))
                .padding(8)
                .style(theme::secondary_button)
                .on_press(Message::ToggleTheme),
            text(if self.dark_mode {
                "Switch to light mode"
            } else {
                "Switch to dark mode"
            })
            .size(12),
            tooltip::Position::Bottom,
        )
        .style(theme::card);
        let mut controls = row![
            env_selector,
            button(text("Environments").size(13))
                .padding([7, 9])
                .style(theme::selectable_button(false))
                .on_press(Message::SwitchView(View::EnvironmentManager)),
            theme_control,
            button(
                row![lucide::settings().size(14), text("Settings").size(13)]
                    .spacing(6)
                    .align_y(Alignment::Center)
            )
            .padding([7, 9])
            .style(theme::selectable_button(false))
            .on_press(Message::SwitchView(View::AppSettings)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if self.active_environment.is_some() {
            controls = controls.push(
                tooltip(
                    button(lucide::info().size(15))
                        .padding(8)
                        .style(theme::selectable_button(self.show_env_info))
                        .on_press(Message::ToggleEnvInfo),
                    text("Environment variables").size(12),
                    tooltip::Position::Bottom,
                )
                .style(theme::card),
            );
        }

        let bar = container(
            navigation
                .push(controls)
                .spacing(10)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .wrap(),
        )
        .padding([8, 12])
        .style(theme::chrome);

        let mut result = column![bar, rule::horizontal(1).style(theme::divider)];
        if let Some(env) = self
            .active_environment
            .as_ref()
            .filter(|_| self.show_env_info)
        {
            let keys = env
                .variables
                .iter()
                .map(|(key, _)| key.as_str())
                .collect::<Vec<_>>();
            let detail = if keys.is_empty() {
                "This environment has no variables.".to_owned()
            } else {
                format!("Available variables: {}", keys.join(", "))
            };
            result = result.push(
                container(
                    column![
                        text("Use {{variable}} in the URL, headers or body.").size(12),
                        text(detail).size(12)
                    ]
                    .spacing(4),
                )
                .padding([8, 14])
                .width(Length::Fill)
                .style(theme::surface),
            );
        }
        result.into()
    }

    fn request_workspace(&self) -> Element<'_, Message> {
        let mut tabs = row![].spacing(4);
        for (index, request) in self.request_tabs.iter().enumerate() {
            let name = if request.url_input.trim().is_empty() {
                format!("New Request {}", index + 1)
            } else {
                let url = &request.url_input;
                let label = url
                    .strip_prefix("https://")
                    .or_else(|| url.strip_prefix("http://"))
                    .unwrap_or(url);
                let length = label.chars().count();
                if length > 32 {
                    let start = label.chars().take(18).collect::<String>();
                    let end = label.chars().skip(length - 13).collect::<String>();
                    format!("{start}…{end}")
                } else {
                    label.to_owned()
                }
            };
            let method = request.method.as_str();
            let selected = index == self.active_request_tab_index;
            tabs = tabs.push(
                button(
                    row![
                        text(method)
                            .size(11)
                            .font(theme::heading_font())
                            .style(move |theme| iced::widget::text::Style {
                                color: Some(theme::palette(theme).method_color(method)),
                            }),
                        text(name).size(13),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                )
                .padding([7, 10])
                .style(theme::selectable_button(selected))
                .on_press(Message::SelectRequestTab(index)),
            );
        }
        let add = tooltip(
            button(lucide::plus().size(15))
                .padding(7)
                .style(theme::secondary_button)
                .on_press(Message::AddRequestTab),
            text("New HTTP request").size(12),
            tooltip::Position::Bottom,
        )
        .style(theme::card);
        let close = tooltip(
            button(lucide::x().size(15))
                .padding(7)
                .style(theme::secondary_button)
                .on_press_maybe(
                    (self.request_tabs.len() > 1)
                        .then_some(Message::CloseRequestTab(self.active_request_tab_index)),
                ),
            text("Close active request").size(12),
            tooltip::Position::Bottom,
        )
        .style(theme::card);

        let strip = container(
            row![
                add,
                close,
                scrollable(tabs)
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(4).scroller_width(4)
                    ))
                    .id(REQUEST_TABS_SCROLL)
                    .width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([7, 12])
        .style(theme::chrome);

        let index = self.active_request_tab_index;
        column![
            strip,
            rule::horizontal(1).style(theme::divider),
            self.request_tabs[index]
                .view(self.dark_mode, self.show_ai_button)
                .map(move |msg| Message::HttpRequestViewMsg(index, msg)),
        ]
        .height(Length::Fill)
        .into()
    }

    fn protocol_workspace(&self, size: iced::Size) -> Element<'_, Message> {
        match self.active_protocol {
            Protocol::Http => self.request_workspace(),
            Protocol::WebSocket => self
                .websocket_view
                .view(size.height)
                .map(Message::WebSocketMsg),
            Protocol::GraphQL => self
                .graphql_view
                .view(self.dark_mode, size)
                .map(Message::GraphQLMsg),
            Protocol::MockServer => self.mock.view.view().map(Message::MockServerMsg),
            Protocol::Ai => self.ai_view.view(&self.theme()).map(Message::AiMsg),
        }
    }

    fn workspace(&self, size: iced::Size) -> Element<'_, Message> {
        let active_theme = self.theme();
        let panels = usize::from(self.show_history) + usize::from(self.show_collections);
        if panels == 0 {
            return self.protocol_workspace(size);
        }

        let mut panel_row = row![];
        if self.show_history {
            panel_row = panel_row.push(
                container(
                    self.history_view
                        .view(&active_theme)
                        .map(Message::HistoryMsg),
                )
                .width(Length::FillPortion(1))
                .height(Length::Fill),
            );
        }
        if self.show_history && self.show_collections {
            panel_row = panel_row.push(rule::vertical(1).style(theme::divider));
        }
        if self.show_collections {
            panel_row = panel_row.push(
                container(
                    self.collection_view
                        .view(&active_theme)
                        .map(Message::CollectionMsg),
                )
                .width(Length::FillPortion(1))
                .height(Length::Fill),
            );
        }

        let panel_width = (size.width * 0.30).clamp(300.0, 360.0) * panels as f32;
        let workspace_width = size.width - panel_width - 1.0;
        if workspace_width >= 500.0 {
            row![
                self.protocol_workspace(iced::Size::new(workspace_width, size.height)),
                rule::vertical(1).style(theme::divider),
                panel_row.width(panel_width).height(Length::Fill),
            ]
            .into()
        } else {
            column![
                container(
                    button(
                        row![
                            lucide::arrow_left().size(14),
                            text("Back to workspace").size(13)
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center)
                    )
                    .padding([6, 9])
                    .style(theme::secondary_button)
                    .on_press(Message::CloseWorkspacePanels)
                )
                .padding([8, 12])
                .width(Length::Fill)
                .style(theme::chrome),
                rule::horizontal(1).style(theme::divider),
                panel_row.height(Length::Fill),
            ]
            .height(Length::Fill)
            .into()
        }
    }

    pub(crate) fn view(&self) -> Element<'_, Message> {
        let content = match self.current_view {
            View::Main => {
                let base = column![
                    self.create_toolbar(),
                    responsive(|size| self.workspace(size))
                ]
                .width(Length::Fill)
                .height(Length::Fill);
                let mut layers = stack![base];

                if self.show_collection_runner {
                    if let Some(runner) = &self.collection_runner_state {
                        let overlay =
                            container(runner.view(&self.theme()).map(Message::CollectionRunnerMsg))
                                .width(Length::Fill)
                                .height(Length::Fill)
                                .padding(20);
                        layers = layers.push(overlay);
                    }
                }
                layers.into()
            }
            View::EnvironmentManager => self.env_manager_view.view().map(Message::EnvManagerMsg),
            View::CookieManager => self
                .cookie_manager_view
                .view(&self.theme())
                .map(Message::CookieManagerMsg),
            View::AppSettings => self.app_settings_view.view().map(Message::AppSettingsMsg),
        };
        stack![
            content,
            self.toast_manager
                .view(&self.theme())
                .map(|()| Message::NoOp),
        ]
        .into()
    }
}
