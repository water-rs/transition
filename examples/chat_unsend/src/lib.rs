//! Chat list with unsend demonstrating `waterui-transition` pixel effects.

use core::time::Duration;

use waterui::animation::Animation;
use waterui::app::App;
use waterui::color::Srgb;
use waterui::prelude::*;
use waterui::{AnyTransition, Edge, OneOf5, PropertyTransition, Transition, preview};
use waterui_transition::{Burn, Disintegrate, Dissolve, Pixelate, Shatter};

/// Which pixel removal transition is applied when unsending a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsendEffect {
    /// Particle dust erosion sweeping from the leading edge.
    Disintegrate,
    /// Fractal noise dissolve with an amber edge glow.
    Dissolve,
    /// Progressive mosaic pixelation and block fade.
    Pixelate,
    /// Advancing fire front with scorch and ember glow.
    Burn,
    /// Voronoi glass-shard fracture with gravity and spin.
    Shatter,
}

impl UnsendEffect {
    const ALL: [Self; 5] = [
        Self::Disintegrate,
        Self::Dissolve,
        Self::Pixelate,
        Self::Burn,
        Self::Shatter,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Disintegrate => "Disintegrate",
            Self::Dissolve => "Dissolve",
            Self::Pixelate => "Pixelate",
            Self::Burn => "Burn",
            Self::Shatter => "Shatter",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ChatMessage {
    id: u64,
    sender: &'static str,
    body: &'static str,
    outgoing: bool,
    effect: UnsendEffect,
}

impl Identifiable for ChatMessage {
    type Id = u64;

    fn id(&self) -> Self::Id {
        self.id
    }
}

fn initial_messages() -> Vec<ChatMessage> {
    vec![
        ChatMessage {
            id: 1,
            sender: "Maya",
            body: "Are the GPU transition shaders ready for the demo?",
            outgoing: false,
            effect: UnsendEffect::Dissolve,
        },
        ChatMessage {
            id: 2,
            sender: "You",
            body: "Just wrapped up Disintegrate, Dissolve, Pixelate, Burn, and Shatter.",
            outgoing: true,
            effect: UnsendEffect::Disintegrate,
        },
        ChatMessage {
            id: 3,
            sender: "You",
            body: "Wait, sent that to the wrong channel — tap Unsend to watch it turn to dust.",
            outgoing: true,
            effect: UnsendEffect::Disintegrate,
        },
        ChatMessage {
            id: 4,
            sender: "Maya",
            body: "Try switching the effect above and sending another message!",
            outgoing: false,
            effect: UnsendEffect::Shatter,
        },
    ]
}

fn effect_button(selected: &Binding<UnsendEffect>, effect: UnsendEffect) -> impl View + use<> {
    button(text(effect.label()))
        .action(move |State(current): State<Binding<UnsendEffect>>| current.set(effect))
        .state(selected)
}

fn message_row(msg: ChatMessage, messages: BindingList<ChatMessage>) -> impl View {
    let bubble_bg = if msg.outgoing {
        Color::from(Srgb::new(0.11, 0.48, 0.96))
    } else {
        Color::from(Srgb::new(0.20, 0.22, 0.27))
    };
    let id = msg.id;
    let effect = msg.effect;
    let insertion =
        PropertyTransition::move_in(Edge::Bottom).combined(PropertyTransition::opacity());
    let timing = Animation::ease_out(Duration::from_millis(700));

    let row = hstack((
        vstack((
            text(msg.sender)
                .font_size(12.0)
                .foreground(Color::from(Srgb::new(0.82, 0.88, 0.98))),
            text(msg.body)
                .font_size(15.0)
                .foreground(Color::from(Srgb::WHITE)),
        ))
        .spacing(4.0)
        .padding_with(EdgeInsets::symmetric(10.0, 14.0))
        .background(bubble_bg)
        .clip(RoundedRectangle::new(14.0)),
        spacer(),
        button(text("Unsend")).action(move || {
            let mut list = messages.clone();
            if let Some(index) = list.position(&id) {
                let _ = list.remove(index);
            }
        }),
    ))
    .spacing(12.0);

    match effect {
        UnsendEffect::Disintegrate => OneOf5::A(
            row.transition(AnyTransition::asymmetric(
                insertion,
                Disintegrate::new().sweep(Edge::Leading),
            ))
            .animation(timing),
        ),
        UnsendEffect::Dissolve => OneOf5::B(
            row.transition(AnyTransition::asymmetric(insertion, Dissolve::new()))
                .animation(timing),
        ),
        UnsendEffect::Pixelate => OneOf5::C(
            row.transition(AnyTransition::asymmetric(insertion, Pixelate::new()))
                .animation(timing),
        ),
        UnsendEffect::Burn => OneOf5::D(
            row.transition(AnyTransition::asymmetric(
                insertion,
                Burn::new().edge(Edge::Bottom),
            ))
            .animation(timing),
        ),
        UnsendEffect::Shatter => OneOf5::E(
            row.transition(AnyTransition::asymmetric(insertion, Shatter::new()))
                .animation(timing),
        ),
    }
}

/// Interactive chat list with unsend pixel transitions.
#[preview]
pub fn demo() -> impl View {
    let messages = BindingList::from(initial_messages());
    let selected = binding(UnsendEffect::Disintegrate);
    let next_id = binding(10_u64);

    let send_messages = messages.clone();
    let send_selected = selected.clone();
    let send_next_id = next_id.clone();

    let reset_messages = messages.clone();

    vstack((
        text("Pixel View Transitions")
            .font_size(24.0)
            .bold(true)
            .foreground(Color::from(Srgb::WHITE)),
        hstack((
            effect_button(&selected, UnsendEffect::ALL[0]),
            effect_button(&selected, UnsendEffect::ALL[1]),
            effect_button(&selected, UnsendEffect::ALL[2]),
            effect_button(&selected, UnsendEffect::ALL[3]),
            effect_button(&selected, UnsendEffect::ALL[4]),
        ))
        .spacing(8.0),
        scroll(
            VStack::for_each(messages.clone(), move |msg| {
                message_row(msg, messages.clone())
            })
            .spacing(10.0),
        ),
        hstack((
            button(text("Send Message")).action(move || {
                let id = send_next_id.snapshot();
                send_next_id.set(id + 1);
                let effect = send_selected.snapshot();
                let mut list = send_messages.clone();
                list.push(ChatMessage {
                    id,
                    sender: "You",
                    body: "Tap Unsend to preview the selected pixel transition.",
                    outgoing: true,
                    effect,
                });
            }),
            button(text("Reset Chat")).action(move || {
                let mut list = reset_messages.clone();
                list.clear();
                for msg in initial_messages() {
                    list.push(msg);
                }
            }),
        ))
        .spacing(12.0),
    ))
    .spacing(16.0)
    .padding_with(EdgeInsets::all(24.0))
    .background(Color::srgb_hex("#0F172A"))
}

/// Application entry point for the chat-unsend demo.
pub fn app(env: Environment) -> App<impl Windows> {
    App::new(env).window(Window::new("Chat Unsend", demo))
}
