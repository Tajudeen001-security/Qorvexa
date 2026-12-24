# GitHub language detection for Qorvexa

Qorvexa application source uses the `.qvx` extension. The Qorvexa compiler and the VS Code extension in `editors/vscode` both recognize that source format.

## Why GitHub may not show Qorvexa yet

GitHub's repository language bar is powered by GitHub Linguist. Linguist detects languages from its maintained `languages.yml` catalog. A VS Code extension does not automatically register a language with GitHub's repository statistics or code viewer.

The Qorvexa `.qvx` extension is not yet registered in Linguist. Until it is accepted, GitHub may omit those source files from language statistics or display cached statistics from an earlier repository analysis. GitHub re-analyzes the default branch asynchronously after a push, so language statistics can lag behind repository changes.

## What is required before requesting Linguist support

Linguist's current contribution guidance requires evidence of real-world usage across public repositories, excluding forks. Its guidance sets a threshold of 2,000 indexed files for extensions expected to appear multiple times in a repository, or 200 indexed files for once-per-repository files, with reasonable distribution across distinct owners and repositories. A language concentrated in its creator's repositories may not satisfy that distribution requirement.

A future contribution should include:

- A stable language definition for `.qvx` in Linguist's `languages.yml`.
- A licensed, TextMate-compatible grammar and representative, licensed samples.
- A GitHub search result showing the extension in real projects across independent repositories.
- Passing Linguist's own test suite and classifier checks.

Do not use `linguist-language=Qorvexa` as a shortcut while Linguist does not know the language. A repository override cannot add a new language to Linguist's catalog.

## Current practical support

- Author application code in `.qvx` files.
- Use the Qorvexa VS Code extension for syntax highlighting, bracket matching, comments, indentation and starter snippets.
- Build web targets with the Qorvexa compiler. Generated JavaScript in the browser output is a compilation target artifact; it is not the language used to author the application.
- Grow adoption through genuine Qorvexa projects and independent contributors before submitting a Linguist language request.
