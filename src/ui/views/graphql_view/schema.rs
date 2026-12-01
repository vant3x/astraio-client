use super::{GraphQLView, Message, SCHEMA_DETAIL_SCROLL};
use crate::protocols::graphql_schema::{get_type_by_name, GraphQLSchema, SchemaType, TypeKind};
use crate::ui::theme;
use iced::{
    widget::{
        button, column, container, pick_list, row, rule, scrollable, text, text_input, tooltip,
        Column, Space,
    },
    Alignment, Element, Font, Length,
};
use iced_fonts::lucide;

impl GraphQLView {
    pub(super) fn create_schema_tab(&self, width: f32) -> Element<'_, Message> {
        let can_fetch = !self.schema_loading && !self.url_input.trim().is_empty();
        let fetch = button(
            row![
                if self.schema_loading {
                    lucide::loader().size(13)
                } else {
                    lucide::refresh_cw().size(13)
                },
                text(if self.schema_loading {
                    "Fetching…"
                } else if self.schema.is_some() {
                    "Refresh"
                } else {
                    "Fetch schema"
                })
                .size(13),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([7, 10])
        .style(if self.schema.is_some() {
            theme::secondary_button
        } else {
            theme::action_button
        })
        .on_press_maybe(can_fetch.then_some(Message::IntrospectSchema));

        let response = button(
            text(if self.schema_show_response {
                "Hide response"
            } else {
                "Show response"
            })
            .size(12),
        )
        .padding([7, 9])
        .style(theme::selectable_button(self.schema_show_response))
        .on_press(Message::ToggleSchemaResponse);

        let tools = row![
            text_input("Search schema types", &self.schema_search)
                .on_input(Message::SchemaSearchChanged)
                .size(13)
                .padding([7, 9])
                .style(theme::field),
            fetch,
            response,
        ]
        .spacing(7)
        .align_y(Alignment::Center);

        let mut browser = column![tools].spacing(8);
        if let Some(error) = &self.schema_error {
            browser = browser.push(
                container(
                    scrollable(
                        text(format!("Schema fetch failed · {error}"))
                            .size(12)
                            .style(|theme| text::Style {
                                color: Some(theme::palette(theme).status_color(500)),
                            })
                            .wrapping(text::Wrapping::WordOrGlyph),
                    )
                    .height(Length::Shrink),
                )
                .max_height(58)
                .width(Length::Fill)
                .padding([6, 8])
                .style(theme::card),
            );
        }

        if let Some(schema) = &self.schema {
            browser = browser.push(self.schema_browser(schema, width));
        } else {
            let (icon, title, detail) = if self.schema_loading {
                (
                    lucide::loader(),
                    "Fetching schema",
                    "Reading the types exposed by the endpoint.",
                )
            } else if self.schema_error.is_some() {
                (
                    lucide::circle_alert(),
                    "Schema unavailable",
                    "Check the endpoint and its authentication, then try again.",
                )
            } else {
                (
                    lucide::network(),
                    "No schema loaded",
                    "Fetch the schema to browse types, fields, and arguments.",
                )
            };
            browser = browser.push(theme::empty_state(icon.size(22), title, detail));
        }

        container(browser)
            .padding(10)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn schema_browser<'a>(&'a self, schema: &'a GraphQLSchema, width: f32) -> Element<'a, Message> {
        let search = self.schema_search.trim().to_ascii_lowercase();
        let types: Vec<_> = schema
            .types
            .iter()
            .filter(|t| t.name.to_ascii_lowercase().contains(&search))
            .collect();
        let selected = self
            .schema_selected_type
            .as_deref()
            .and_then(|name| get_type_by_name(schema, name));

        let mut roots = row![]
            .spacing(6)
            .width(Length::Fill)
            .align_y(Alignment::Center);
        for (operation, name) in [
            ("Query", &schema.query_type),
            ("Mutation", &schema.mutation_type),
            ("Subscription", &schema.subscription_type),
        ] {
            if let Some(root) = name
                .as_ref()
                .and_then(|name| get_type_by_name(schema, name))
            {
                roots = roots.push(
                    button(text(operation).size(12))
                        .style(theme::selectable_button(
                            selected.is_some_and(|t| t.name == root.name),
                        ))
                        .padding([5, 8])
                        .on_press(Message::SchemaTypeSelected(root.name.clone())),
                );
            }
        }

        let count = if search.is_empty() {
            format!("{} types", types.len())
        } else {
            format!("{}/{} types", types.len(), schema.types.len())
        };
        let details = match selected {
            Some(ty) => type_details(schema, ty),
            None => theme::empty_state(
                lucide::book_open().size(20),
                "Choose a type",
                "Select a type to see its fields and related types.",
            ),
        };
        let wide = width >= 760.0;
        let body: Element<'a, Message> = if wide {
            let mut list = column![].spacing(3);
            for ty in &types {
                list = list.push(
                    button(
                        column![
                            text(&ty.name)
                                .size(13)
                                .font(Font::MONOSPACE)
                                .wrapping(text::Wrapping::WordOrGlyph),
                            text(ty.kind.to_string()).size(11).style(theme::muted_text),
                        ]
                        .spacing(2),
                    )
                    .width(Length::Fill)
                    .padding([5, 8])
                    .style(theme::selectable_button(
                        selected.is_some_and(|s| s.name == ty.name),
                    ))
                    .on_press(Message::SchemaTypeSelected(ty.name.clone())),
                );
            }
            if types.is_empty() {
                list = list.push(text("No matching types").size(12).style(theme::muted_text));
            }
            row![
                container(
                    column![
                        text(count).size(11).style(theme::muted_text),
                        scrollable(list)
                            .height(Length::Fill)
                            .direction(theme::panel_scrollbar()),
                    ]
                    .spacing(5),
                )
                .padding(7)
                .width((width * 0.26).clamp(190.0, 280.0))
                .height(Length::Fill)
                .style(theme::card),
                details,
            ]
            .spacing(8)
            .height(Length::Fill)
            .into()
        } else {
            let selection = selected
                .filter(|ty| types.iter().any(|candidate| candidate.name == ty.name))
                .map(|ty| ty.name.as_str());
            let names: Vec<_> = types.iter().map(|ty| ty.name.as_str()).collect();
            let chooser: Element<'a, Message> = if names.is_empty() {
                text("No matching types")
                    .size(12)
                    .style(theme::muted_text)
                    .into()
            } else {
                pick_list(names, selection, |name| {
                    Message::SchemaTypeSelected(name.to_owned())
                })
                .placeholder("Choose a matching type")
                .text_size(13)
                .padding([6, 9])
                .width(Length::Fill)
                .style(theme::picker)
                .into()
            };
            column![
                row![chooser, text(count).size(11).style(theme::muted_text)]
                    .spacing(8)
                    .align_y(Alignment::Center),
                details,
            ]
            .spacing(7)
            .height(Length::Fill)
            .into()
        };

        column![roots.wrap(), body]
            .spacing(6)
            .height(Length::Fill)
            .into()
    }
}

fn type_details<'a>(schema: &'a GraphQLSchema, ty: &'a SchemaType) -> Element<'a, Message> {
    let mut detail = column![row![
        text(&ty.name)
            .size(17)
            .font(theme::heading_font())
            .wrapping(text::Wrapping::WordOrGlyph),
        text(ty.kind.to_string()).size(12).style(theme::muted_text),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .wrap(),]
    .spacing(8);
    if let Some(description) = description(ty.description.as_deref()) {
        detail = detail.push(description);
    }

    for (label, types) in [
        ("Implements", &ty.interfaces),
        ("Possible types", &ty.possible_types),
    ] {
        if !types.is_empty() {
            let mut references = row![text(label).size(12).style(theme::muted_text)]
                .align_y(Alignment::Center)
                .spacing(5)
                .width(Length::Fill);
            for name in types {
                references = references.push(type_reference(schema, name));
            }
            detail = detail.push(references.wrap());
        }
    }

    if !ty.fields.is_empty() {
        detail = detail.push(section_label("Fields", ty.fields.len()));
        for field in &ty.fields {
            let mut entry = column![row![
                text(&field.name)
                    .font(Font::MONOSPACE)
                    .size(13)
                    .wrapping(text::Wrapping::WordOrGlyph),
                type_reference(schema, &field.return_type),
                Space::new().width(Length::Fill),
                tooltip(
                    button(
                        row![lucide::plus().size(13), text("Insert").size(12)]
                            .align_y(Alignment::Center)
                            .spacing(4)
                    )
                    .padding([4, 6])
                    .style(theme::secondary_button)
                    .on_press(Message::InsertFieldIntoQuery(field.clone())),
                    text(
                        if field
                            .args
                            .iter()
                            .any(|arg| arg.arg_type.ends_with('!') && arg.default_value.is_none())
                        {
                            "Insert at the query cursor and declare the required variables."
                        } else {
                            "Insert at the query cursor"
                        }
                    )
                    .size(12),
                    tooltip::Position::Bottom,
                )
                .style(theme::card),
            ]
            .spacing(5)
            .align_y(Alignment::Center),]
            .spacing(4);
            if let Some(deprecated) =
                deprecation(field.is_deprecated, field.deprecation_reason.as_deref())
            {
                entry = entry.push(deprecated);
            }
            if let Some(description) = description(field.description.as_deref()) {
                entry = entry.push(description);
            }
            if !field.args.is_empty() {
                let mut arguments =
                    column![text("Arguments").size(11).font(theme::heading_font())].spacing(4);
                for arg in &field.args {
                    arguments = arguments.push(input_details(
                        schema,
                        &arg.name,
                        &arg.arg_type,
                        arg.default_value.as_deref(),
                        arg.description.as_deref(),
                    ));
                }
                entry = entry.push(
                    container(arguments)
                        .padding([4, 8])
                        .width(Length::Fill)
                        .style(theme::chrome),
                );
            }
            detail = detail
                .push(rule::horizontal(1).style(theme::divider))
                .push(entry);
        }
    }

    if !ty.input_fields.is_empty() {
        detail = detail.push(section_label("Input fields", ty.input_fields.len()));
        for field in &ty.input_fields {
            detail = detail.push(input_details(
                schema,
                &field.name,
                &field.field_type,
                field.default_value.as_deref(),
                field.description.as_deref(),
            ));
        }
    }

    if !ty.enum_values.is_empty() {
        detail = detail.push(section_label("Enum values", ty.enum_values.len()));
        for value in &ty.enum_values {
            let mut entry = column![text(&value.name).size(12).font(Font::MONOSPACE)].spacing(3);
            if let Some(deprecated) =
                deprecation(value.is_deprecated, value.deprecation_reason.as_deref())
            {
                entry = entry.push(deprecated);
            }
            if let Some(description) = description(value.description.as_deref()) {
                entry = entry.push(description);
            }
            detail = detail.push(entry);
        }
    }

    container(
        scrollable(detail.padding(10))
            .height(Length::Fill)
            .direction(theme::panel_scrollbar())
            .id(SCHEMA_DETAIL_SCROLL),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::card)
    .into()
}

fn type_reference<'a>(schema: &GraphQLSchema, reference: &'a str) -> Element<'a, Message> {
    let name = reference.trim_matches(['[', ']', '!']);
    let label = text(reference)
        .size(12)
        .font(Font::MONOSPACE)
        .wrapping(text::Wrapping::WordOrGlyph);
    if get_type_by_name(schema, name).is_some() {
        button(label)
            .padding([3, 5])
            .style(|theme, status| {
                let mut style = theme::selectable_button(false)(theme, status);
                style.text_color = theme::palette(theme).status_color(300);
                style
            })
            .on_press(Message::SchemaTypeSelected(name.to_owned()))
            .into()
    } else {
        label.style(theme::muted_text).into()
    }
}

fn section_label(label: &str, count: usize) -> Element<'_, Message> {
    text(format!("{label} ({count})"))
        .size(13)
        .font(theme::heading_font())
        .into()
}

fn description(value: Option<&str>) -> Option<Element<'_, Message>> {
    value.filter(|s| !s.trim().is_empty()).map(|s| {
        text(s)
            .size(12)
            .style(theme::muted_text)
            .wrapping(text::Wrapping::WordOrGlyph)
            .into()
    })
}

fn deprecation(is_deprecated: bool, reason: Option<&str>) -> Option<Element<'_, Message>> {
    is_deprecated.then(|| {
        let label = reason.filter(|s| !s.trim().is_empty()).map_or_else(
            || "Deprecated".to_owned(),
            |reason| format!("Deprecated · {reason}"),
        );
        text(label)
            .size(11)
            .style(|theme| text::Style {
                color: Some(theme::palette(theme).status_color(400)),
            })
            .wrapping(text::Wrapping::WordOrGlyph)
            .into()
    })
}

fn input_details<'a>(
    schema: &GraphQLSchema,
    name: &'a str,
    value_type: &'a str,
    default: Option<&'a str>,
    note: Option<&'a str>,
) -> Column<'a, Message> {
    let mut signature = row![
        text(name)
            .size(12)
            .font(Font::MONOSPACE)
            .wrapping(text::Wrapping::WordOrGlyph),
        type_reference(schema, value_type),
    ]
    .spacing(5)
    .align_y(Alignment::Center)
    .width(Length::Fill);
    if let Some(default) = default {
        signature = signature.push(
            text(format!("= {default}"))
                .size(11)
                .font(Font::MONOSPACE)
                .style(theme::muted_text)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    let mut content = column![signature.wrap()].spacing(3);
    if let Some(note) = description(note) {
        content = content.push(note);
    }
    content
}

pub(super) fn field_selection(
    schema: Option<&GraphQLSchema>,
    field: &crate::protocols::graphql_schema::SchemaField,
) -> String {
    let arguments = field
        .args
        .iter()
        .filter(|argument| argument.arg_type.ends_with('!') && argument.default_value.is_none())
        .map(|argument| format!("{}: ${}", argument.name, argument.name))
        .collect::<Vec<_>>();
    let mut selection = field.name.clone();
    if !arguments.is_empty() {
        selection.push_str(&format!("({})", arguments.join(", ")));
    }
    let name = field.return_type.trim_matches(['[', ']', '!']);
    if schema
        .and_then(|schema| get_type_by_name(schema, name))
        .is_some_and(|ty| {
            matches!(
                ty.kind,
                TypeKind::Object | TypeKind::Interface | TypeKind::Union
            )
        })
    {
        selection.push_str(" { __typename }");
    }
    selection
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::graphql_schema::{SchemaArg, SchemaField};

    #[test]
    fn inserts_a_composite_selection_into_the_existing_operation() {
        let schema = GraphQLSchema {
            types: vec![SchemaType {
                name: "Country".to_owned(),
                kind: TypeKind::Object,
                description: None,
                fields: vec![],
                input_fields: vec![],
                enum_values: vec![],
                interfaces: vec![],
                possible_types: vec![],
            }],
            ..GraphQLSchema::default()
        };
        let mut view = GraphQLView::default();
        view.update(Message::IntrospectSchema);
        view.update(Message::SchemaReceived(Ok(schema), false));
        view.update(Message::InsertFieldIntoQuery(SchemaField {
            name: "country".to_owned(),
            description: None,
            args: vec![
                SchemaArg {
                    name: "code".to_owned(),
                    arg_type: "ID!".to_owned(),
                    description: None,
                    default_value: None,
                },
                SchemaArg {
                    name: "locale".to_owned(),
                    arg_type: "String!".to_owned(),
                    description: None,
                    default_value: Some("\"en\"".to_owned()),
                },
            ],
            return_type: "[Country!]!".to_owned(),
            is_deprecated: false,
            deprecation_reason: None,
        }));

        assert_eq!(view.active_tab, super::super::TabId::Query);
        let query = view.query_input.text();
        assert!(query.starts_with("{\n  country(code: $code) { __typename }\n"));
        assert!(query.contains("countries {"));
    }
}
