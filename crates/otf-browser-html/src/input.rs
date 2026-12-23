/// More input is needed, or waiting text must be handed over, before going on.
#[derive(Debug)]
pub(crate) struct Wait;

/// Input that arrives in pieces, with its line endings made uniform.
#[derive(Debug, Default)]
pub(crate) struct Input {
    buffer: String,
    position: usize,
    /// The last piece ended in a carriage return, already passed on as a line
    /// feed. If a line feed comes next, it is the same line ending.
    after_return: bool,
    finished: bool,
}

impl Input {
    /// Adds a piece, and drops what has been read from the
    /// [`buffer`](Self::buffer). Returns how many bytes that was. Nothing is added
    /// after [`finish`](Self::finish).
    pub(crate) fn push(&mut self, mut piece: &str) -> usize {
        if self.finished || piece.is_empty() {
            return 0;
        }
        if self.after_return {
            piece = piece.strip_prefix('\n').unwrap_or(piece);
        }
        self.after_return = piece.ends_with('\r');
        let read = std::mem::take(&mut self.position);
        self.buffer.drain(..read);

        let mut lines = piece.split('\r');
        self.buffer.push_str(lines.next().unwrap_or_default());
        for line in lines {
            self.buffer.push('\n');
            self.buffer
                .push_str(line.strip_prefix('\n').unwrap_or(line));
        }
        read
    }

    pub(crate) fn finish(&mut self) {
        self.finished = true;
    }

    pub(crate) fn is_finished(&self) -> bool {
        self.finished
    }

    /// All that is kept, read or not.
    pub(crate) fn buffer(&self) -> &str {
        &self.buffer
    }

    /// How much of the [`buffer`](Self::buffer) has been read.
    pub(crate) fn position(&self) -> usize {
        self.position
    }

    /// What has not been read.
    pub(crate) fn rest(&self) -> &str {
        self.buffer.get(self.position..).unwrap_or_default()
    }

    /// Reads one character, or `None` at the end of the input.
    pub(crate) fn consume(&mut self) -> Result<Option<char>, Wait> {
        match self.rest().chars().next() {
            Some(c) => {
                self.skip(c.len_utf8());
                Ok(Some(c))
            }
            None if self.finished => Ok(None),
            None => Err(Wait),
        }
    }

    /// Puts back what [`consume`](Self::consume) just gave.
    pub(crate) fn put_back(&mut self, c: Option<char>) {
        let size = c.map_or(0, char::len_utf8);
        self.position = self.position.saturating_sub(size);
    }

    /// Moves on by a number of bytes, which must end between two characters.
    pub(crate) fn skip(&mut self, bytes: usize) {
        self.position = self.position.saturating_add(bytes);
    }

    /// Reads up to the first byte that `stop` accepts, or all there is. `stop`
    /// must accept ASCII only.
    pub(crate) fn run(&mut self, stop: impl Fn(u8) -> bool) -> &str {
        let start = self.position;
        let size = self
            .rest()
            .bytes()
            .position(stop)
            .unwrap_or(self.rest().len());
        self.skip(size);
        self.buffer.get(start..self.position).unwrap_or_default()
    }

    /// Reads `word` if it comes next, whatever the case of its letters.
    pub(crate) fn consume_word(&mut self, word: &str, ignore_case: bool) -> Result<bool, Wait> {
        let mut rest = self.rest().bytes();
        for expected in word.bytes() {
            match rest.next() {
                Some(b) if b == expected || ignore_case && b.eq_ignore_ascii_case(&expected) => {}
                None if !self.finished => return Err(Wait),
                _ => return Ok(false),
            }
        }
        self.skip(word.len());
        Ok(true)
    }
}
