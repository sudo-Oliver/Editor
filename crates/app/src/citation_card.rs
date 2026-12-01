//! What add-ons say about a source (notes, annotations in its PDF, links),
//! drawn the same way in the citation picker's details and the hover card.

use std::rc::Rc;

use addon_api::{InfoAction, InfoSection};
use gpui::{App, Div, FontWeight, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, svg};

use crate::theme;

/// How many marked passages show before "and N more".
const MARKS_SHOWN: usize = 12;
const MARKS_SHOWN_COMPACT: usize = 4;

/// `compact` is the hover card: fewer passages, one line each.
pub fn source_info(
    sections: &[InfoSection],
    actions: &[InfoAction],
    compact: bool,
    id: &'static str,
    on_action: impl Fn(&str, &mut Window, &mut App) + 'static,
) -> Div {
    let palette = theme::palette();
    let muted = theme::color(palette.ui_muted);
    let on_action = Rc::new(on_action);
    let mut column = div().flex().flex_col().gap(px(6.)).pt(px(6.)).border_t_1().border_color(theme::color(palette.divider)).text_size(px(12.));
    if !actions.is_empty() {
        let mut row = div().flex().flex_wrap().gap(px(12.));
        for (index, action) in actions.iter().enumerate() {
            let (on_action, action_id) = (on_action.clone(), action.id.clone());
            let icon = crate::assets::known_icon(&action.icon);
            row = row.child(
                div()
                    .id((id, index))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .text_color(theme::color(palette.accent))
                    .hover(|style| style.underline())
                    .when_some(icon, |element, name| element.child(svg().path(format!("icons/{name}.svg")).size(px(12.)).flex_none().text_color(theme::color(palette.accent))))
                    .child(action.label.clone())
                    .on_click(move |_, window, cx| on_action(&action_id, window, cx)),
            );
        }
        column = column.child(row);
    }
    for section in sections {
        column = column.child(div().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(muted).child(section.title.clone()));
        if !section.text.is_empty() {
            column = column.child(div().max_h(px(if compact { 60. } else { 160. })).overflow_hidden().child(section.text.clone()));
        }
        let shown = if compact { MARKS_SHOWN_COMPACT } else { MARKS_SHOWN };
        for mark in section.marks.iter().take(shown) {
            column = column.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(div().flex_none().w(px(3.)).rounded(px(1.5)).bg(theme::mark_color(&mark.color)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(1.))
                            .child(div().when(compact, |text| text.truncate()).when(!compact, |text| text.max_h(px(64.)).overflow_hidden()).child(mark.text.clone()))
                            .when(!mark.comment.is_empty(), |element| {
                                element.child(div().italic().text_color(muted).when(compact, |text| text.truncate()).child(mark.comment.clone()))
                            })
                            .when(!mark.page.is_empty() && !compact, |element| element.child(div().text_size(px(11.)).text_color(muted).child(format!("p. {}", mark.page)))),
                    ),
            );
        }
        // The hover card stays short; its title tells how many there are.
        if section.marks.len() > shown && !compact {
            column = column.child(div().text_size(px(11.)).text_color(muted).child(format!("and {} more", section.marks.len() - shown)));
        }
    }
    column
}
