//! One choice of the player's that the session acts on, as far as the client
//! told it.

/// The choice an admission was last told.
///
/// The session never refuses a choice for its age, and the queue to it keeps
/// its order. So a choice the queue took is one the session has, and nothing
/// waits for an answer. Movement, casting and spellbook departures are
/// different: the player's input depends on which one is in force, so those
/// wait for the session to confirm them.
#[derive(Clone, Debug)]
pub struct Told<T>(Option<(u64, T)>);

impl<T> Default for Told<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Clone + PartialEq> Told<T> {
    /// The choice last told, in whichever admission.
    pub fn last(&self) -> Option<&T> {
        self.0.as_ref().map(|(_, choice)| choice)
    }

    /// Whether admission `session` was told any choice.
    pub fn told(&self, session: u64) -> bool {
        self.0.as_ref().is_some_and(|(told, _)| *told == session)
    }

    /// The admission starts with this choice, so it need not be told.
    pub fn starts_with(&mut self, session: u64, choice: T) {
        self.0 = Some((session, choice));
    }

    /// Tells admission `session` the choice through `send`, unless it was
    /// told already. A choice `send` could not queue is told again next time.
    pub fn tell(&mut self, session: u64, choice: &T, send: impl FnOnce() -> bool) {
        let known = matches!(&self.0, Some((told, last)) if *told == session && last == choice);
        if !known && send() {
            self.0 = Some((session, choice.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_told_once_to_each_admission_and_again_when_it_changes() {
        let mut told = Told::default();
        let mut sent = Vec::new();
        for (session, choice) in [(1, 'a'), (1, 'a'), (1, 'b'), (2, 'b'), (2, 'b')] {
            told.tell(session, &choice, || {
                sent.push((session, choice));
                true
            });
        }
        assert_eq!(sent, [(1, 'a'), (1, 'b'), (2, 'b')]);
        assert_eq!(told.last(), Some(&'b'));
        assert!(told.told(2) && !told.told(1));
    }

    #[test]
    fn a_choice_the_queue_did_not_take_is_told_again() {
        let mut told = Told::default();
        told.tell(1, &'a', || false);
        assert!(!told.told(1));
        let mut sent = false;
        told.tell(1, &'a', || {
            sent = true;
            true
        });
        assert!(sent);
    }

    #[test]
    fn what_an_admission_starts_with_is_not_told() {
        let mut told = Told::default();
        told.starts_with(1, 'a');
        told.tell(1, &'a', || panic!("told what it starts with"));
        assert!(told.told(1));
    }
}
