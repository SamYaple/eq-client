//! Reads a recording back, and makes others from it by moving what happened
//! to other frames.
use super::{BUTTONS, Control, Frame, Input, KEYS, Outcome, SCHEMA, Setup};
use bevy::prelude::*;
use serde_json::Value;

/// A whole run.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::ui_replay) struct Recording {
    pub(in crate::ui_replay) setup: Setup,
    pub(in crate::ui_replay) frames: Vec<Frame>,
}

fn text(value: &Value) -> Result<String, String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("expected words, not {value}"))
}

/// Read from its digits, which name the nearest `f32` themselves.
fn number(value: &Value) -> Result<f32, String> {
    value
        .as_number()
        .and_then(|number| number.to_string().parse().ok())
        .ok_or_else(|| format!("expected a number, not {value}"))
}

fn pair(value: &Value) -> Result<Vec2, String> {
    Ok(Vec2::new(number(&value[0])?, number(&value[1])?))
}

fn control(value: &Value) -> Result<Control, String> {
    Ok(Control {
        window: text(&value["window"])?,
        id: text(&value["id"])?,
    })
}

/// The one entry of `{"what": value}`, or a bare `"what"`.
fn entry(value: &Value) -> Result<(&str, &Value), String> {
    match value {
        Value::String(what) => Ok((what, &Value::Null)),
        Value::Object(fields) if fields.len() == 1 => fields
            .iter()
            .next()
            .map(|(what, value)| (what.as_str(), value))
            .ok_or_else(String::new),
        _ => Err(format!("expected one entry, not {value}")),
    }
}

fn input(value: &Value) -> Result<Input, String> {
    let (what, value) = entry(value)?;
    let button = |down| {
        BUTTONS
            .iter()
            .find(|(_, name)| Some(*name) == value.as_str())
            .map(|(button, _)| Input::Button(*button, down))
            .ok_or_else(|| format!("no mouse button is called {value}"))
    };
    let key = |down, repeat| {
        KEYS.iter()
            .find(|key| Some(format!("{key:?}").as_str()) == value.as_str())
            .map(|key| Input::Key {
                key: *key,
                down,
                repeat,
            })
            .ok_or_else(|| format!("no key is called {value}"))
    };
    match what {
        "move" => Ok(Input::Move(pair(value)?)),
        "leave" => Ok(Input::Leave),
        "motion" => Ok(Input::Motion(pair(value)?)),
        "down" => button(true),
        "up" => button(false),
        "lines" | "pixels" => Ok(Input::Wheel {
            lines: what == "lines",
            by: pair(value)?,
        }),
        "key_down" => key(true, false),
        "key_repeat" => key(true, true),
        "key_up" => key(false, false),
        "focus" => Ok(Input::Focus(
            value.as_bool().ok_or("focus is true or false")?,
        )),
        "keyboard_lost" => Ok(Input::KeyboardLost),
        _ => Err(format!("no input is called {what}")),
    }
}

/// A place in the order things were first seen in.
fn nth(value: &Value) -> Result<usize, String> {
    value
        .as_u64()
        .and_then(|nth| usize::try_from(nth).ok())
        .ok_or_else(|| format!("expected a whole number, not {value}"))
}

/// Something, or nothing where the recording says null.
fn maybe<T>(value: &Value, read: fn(&Value) -> Result<T, String>) -> Result<Option<T>, String> {
    (!value.is_null()).then(|| read(value)).transpose()
}

fn outcome(value: &Value) -> Result<Outcome, String> {
    let (what, value) = entry(value)?;
    match what {
        "opened" => Ok(Outcome::Opened(text(value)?)),
        "closed" => Ok(Outcome::Closed(text(value)?)),
        "clicked" => Ok(Outcome::Clicked(control(value)?)),
        "admission" => Ok(Outcome::Admission(nth(value)?)),
        "target" => Ok(Outcome::Target(maybe(value, nth)?)),
        "asks" => Ok(Outcome::Asks(maybe(value, |value| {
            Ok((text(&value[0])?, nth(&value[1])?))
        })?)),
        "dialog" => Ok(Outcome::Dialog(maybe(value, nth)?)),
        _ => Err(format!("no outcome is called {what}")),
    }
}

/// Every entry of a list that may be left out.
fn list<T>(value: &Value, read: fn(&Value) -> Result<T, String>) -> Result<Vec<T>, String> {
    match value {
        Value::Null => Ok(Vec::new()),
        Value::Array(entries) => entries.iter().map(read).collect(),
        _ => Err(format!("expected a list, not {value}")),
    }
}

fn frame(row: &Value) -> Result<Frame, String> {
    Ok(Frame {
        us: row["us"].as_u64().ok_or("a frame has no length")?,
        input: list(&row["input"], input)?,
        script: row["script"] == true,
        news: list(&row["news"], text)?,
        on: match &row["on"] {
            Value::Null => None,
            on => Some((control(on)?, pair(&row["at"])?)),
        },
        did: list(&row["did"], outcome)?,
    })
}

fn setup(row: &Value) -> Result<Setup, String> {
    if row["schema"] != SCHEMA {
        return Err(format!("expected schema {SCHEMA}, not {}", row["schema"]));
    }
    let side = |index: usize| {
        row["size"][index]
            .as_u64()
            .and_then(|side| u32::try_from(side).ok())
            .ok_or("the window has no size")
    };
    Ok(Setup {
        build: row["build"].as_str().map(str::to_owned),
        client: text(&row["client"])?,
        size: UVec2::new(side(0)?, side(1)?),
        scale: number(&row["scale"])?,
        ui_scale: number(&row["ui_scale"])?,
        windows: list(&row["windows"], text)?,
    })
}

impl Recording {
    /// Reads a recording's lines, or says which line is wrong.
    pub(in crate::ui_replay) fn parse(lines: &str) -> Result<Self, String> {
        let mut rows = lines
            .lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty())
            .map(|(index, line)| {
                let row: Value = serde_json::from_str(line)
                    .map_err(|error| format!("line {}: {error}", index + 1))?;
                Ok::<_, String>((index + 1, row))
            });
        let (_, first) = rows.next().ok_or("the recording is empty")??;
        let setup = setup(&first).map_err(|error| format!("line 1: {error}"))?;
        let mut frames = Vec::new();
        for row in rows {
            let (line, row) = row?;
            if let Value::Array(quiet) = &row["quiet_us"] {
                for us in quiet {
                    let us = us
                        .as_u64()
                        .ok_or_else(|| format!("line {line}: a frame has no length"))?;
                    frames.push(Frame { us, ..default() });
                }
            } else {
                frames.push(frame(&row).map_err(|error| format!("line {line}: {error}"))?);
            }
        }
        Ok(Self { setup, frames })
    }

    /// The same run on a slower machine: every `count` frames become one,
    /// which reads all their input and news at once. What the frames did is
    /// left out, since the slower run need not do the same.
    pub(in crate::ui_replay) fn joined(&self, count: usize) -> Self {
        let frames = self
            .frames
            .chunks(count)
            .map(|frames| {
                let mut one = Frame::default();
                for frame in frames {
                    one.us += frame.us;
                    one.input.extend(&frame.input);
                    one.script |= frame.script;
                    one.news.extend(frame.news.iter().cloned());
                    one.on = frame.on.clone().or(one.on);
                }
                one
            })
            .collect();
        Self {
            setup: self.setup.clone(),
            frames,
        }
    }

    /// The frames that took an update of this kind, once for each.
    pub(in crate::ui_replay) fn news(&self, kind: &str) -> Vec<usize> {
        self.frames
            .iter()
            .enumerate()
            .flat_map(|(at, frame)| {
                let count = frame.news.iter().filter(|news| *news == kind).count();
                std::iter::repeat_n(at, count)
            })
            .collect()
    }

    /// The same run with the `nth` update of this kind taken in frame `to`
    /// instead, after any news already there. What the frames did is left
    /// out, as for [`Self::joined`].
    pub(in crate::ui_replay) fn moved(&self, kind: &str, nth: usize, to: usize) -> Self {
        let mut moved = self.joined(1);
        let from = self.news(kind)[nth];
        let before = self.news(kind)[..nth]
            .iter()
            .filter(|at| **at == from)
            .count();
        let news = &mut moved.frames[from].news;
        let index = news
            .iter()
            .enumerate()
            .filter(|(_, news)| *news == kind)
            .nth(before)
            .map(|(index, _)| index)
            .expect("the frame took this update");
        let news = news.remove(index);
        moved.frames[to].news.push(news);
        moved
    }
}
