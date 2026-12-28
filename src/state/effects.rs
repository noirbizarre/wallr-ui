//! wallr's image effects, which apply to every monitor.
//!
//! They are kept apart from [`super::Settings`] because wallr only reads them
//! from its configuration file: they cannot be previewed or applied, only saved.

use super::library::Problem;
use crate::i18n::noop;

/// One of the settings of the `effects` section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageEffect {
    Brightness,
    Contrast,
    Saturation,
    Gamma,
    Blur,
    Grayscale,
    Sepia,
    Vignette,
}

impl ImageEffect {
    pub(crate) const ALL: [Self; 8] = [
        Self::Brightness,
        Self::Contrast,
        Self::Saturation,
        Self::Gamma,
        Self::Blur,
        Self::Grayscale,
        Self::Sepia,
        Self::Vignette,
    ];

    /// The key in wallr's `effects` section.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Brightness => "brightness",
            Self::Contrast => "contrast",
            Self::Saturation => "saturation",
            Self::Gamma => "gamma",
            Self::Blur => "blur",
            Self::Grayscale => "grayscale",
            Self::Sepia => "sepia",
            Self::Vignette => "vignette",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Brightness => noop("Brightness"),
            Self::Contrast => noop("Contrast"),
            Self::Saturation => noop("Saturation"),
            Self::Gamma => noop("Gamma"),
            Self::Blur => noop("Blur"),
            Self::Grayscale => noop("Grayscale"),
            Self::Sepia => noop("Sepia"),
            Self::Vignette => noop("Vignette"),
        }
    }

    /// The values wallr accepts. It refuses the whole file for any other.
    pub(crate) fn range(self) -> (f64, f64) {
        match self {
            Self::Brightness => (-1.0, 1.0),
            Self::Contrast | Self::Saturation => (0.0, 3.0),
            Self::Gamma => (0.1, 4.0),
            Self::Blur => (0.0, 32.0),
            Self::Grayscale | Self::Sepia | Self::Vignette => (0.0, 1.0),
        }
    }

    /// The value that leaves the wallpaper as it is.
    pub(crate) fn neutral(self) -> f64 {
        match self {
            Self::Contrast | Self::Saturation | Self::Gamma => 1.0,
            _ => 0.0,
        }
    }
}

/// A value for each effect, in thousandths so that they compare exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Values([i32; 8]);

impl Default for Values {
    fn default() -> Self {
        let mut values = Self([0; 8]);
        for effect in ImageEffect::ALL {
            values.set(effect, effect.neutral());
        }
        values
    }
}

impl Values {
    pub(crate) fn get(&self, effect: ImageEffect) -> f64 {
        f64::from(self.0[effect as usize]) / 1000.0
    }

    pub(crate) fn set(&mut self, effect: ImageEffect, value: f64) {
        let (min, max) = effect.range();
        self.0[effect as usize] = (value.clamp(min, max) * 1000.0).round() as i32;
    }
}

/// What the file holds and what the controls show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ImageEffects {
    saved: Values,
    draft: Values,
    /// Whether the file has been read. Until then nothing can be edited, so
    /// that a default never overwrites the user's value.
    pub(crate) loaded: bool,
    /// Why the file could not be read.
    pub(crate) problem: Option<Problem>,
}

impl ImageEffects {
    pub(crate) fn draft(&self) -> &Values {
        &self.draft
    }

    /// Record what the file holds. An unsaved edit is kept.
    pub(crate) fn load(&mut self, file: Values) {
        for effect in ImageEffect::ALL {
            let i = effect as usize;
            if self.draft.0[i] == self.saved.0[i] {
                self.draft.0[i] = file.0[i];
            }
        }
        self.saved = file;
        self.loaded = true;
        self.problem = None;
    }

    pub(crate) fn set(&mut self, effect: ImageEffect, value: f64) {
        if self.loaded {
            self.draft.set(effect, value);
        }
    }

    /// Back to the values that change nothing.
    pub(crate) fn reset(&mut self) {
        if self.loaded {
            self.draft = Values::default();
        }
    }

    /// Back to the saved values.
    pub(crate) fn discard(&mut self) {
        self.draft = self.saved;
    }

    /// What a save has to write.
    pub(crate) fn changes(&self) -> Vec<(ImageEffect, f64)> {
        ImageEffect::ALL
            .into_iter()
            .filter(|&e| self.draft.0[e as usize] != self.saved.0[e as usize])
            .map(|e| (e, self.draft.get(e)))
            .collect()
    }

    pub(crate) fn has_changes(&self) -> bool {
        self.saved != self.draft
    }

    /// Record that `written` reached the file.
    pub(crate) fn saved(&mut self, written: &[(ImageEffect, f64)]) {
        for &(effect, value) in written {
            self.saved.set(effect, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn only_the_edited_effects_are_saved() {
        let mut effects = ImageEffects::default();
        effects.load(Values::default());

        effects.set(ImageEffect::Blur, 4.0);

        assert_eq!(effects.changes(), [(ImageEffect::Blur, 4.0)]);
    }

    #[test]
    fn nothing_is_edited_before_the_file_is_read() {
        let mut effects = ImageEffects::default();

        effects.set(ImageEffect::Blur, 4.0);

        assert!(!effects.has_changes());
    }

    #[test]
    fn reading_the_file_again_keeps_the_unsaved_edits() {
        let mut effects = ImageEffects::default();
        effects.load(Values::default());
        effects.set(ImageEffect::Blur, 4.0);
        let mut file = Values::default();
        file.set(ImageEffect::Sepia, 0.5);

        effects.load(file);

        assert_eq!(effects.draft().get(ImageEffect::Sepia), 0.5);
        assert_eq!(effects.changes(), [(ImageEffect::Blur, 4.0)]);
    }
}
