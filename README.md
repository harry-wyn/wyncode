# Wyncode

An open-source terminal coding agent written in Rust. Wyncode is a fork of
[OpenAI Codex](https://github.com/openai/codex), licensed under Apache-2.0.

It defaults to DeepSeek V4.1 Flash (`deepseek-flash`) and reads `CLAUDE.md` and
`AGENTS.md` project instructions.

## Install

```sh
scripts/install-wyncode.sh
```

This builds the release binary and links `wyncode` and `wyn` in `~/.local/bin`.

## API key

Set `DEEPSEEK_API_KEY`, or save your key to `~/.config/deepseek/api-key`.

## Settings

Settings and sessions live in `~/.wyncode`. Set `WYNCODE_HOME` to move them.
