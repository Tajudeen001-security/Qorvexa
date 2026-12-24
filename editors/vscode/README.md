# Qorvexa language support for Visual Studio Code

This source extension associates `.qvx` files with the Qorvexa language ID and provides TextMate syntax highlighting, comment toggling, bracket matching, indentation and starter snippets for functions, UI components, applications, events and backend handlers.

## Install from this repository

1. Open the Qorvexa repository in VS Code.
2. Copy this `editors/vscode` folder into your VS Code extensions directory as `qorvexa-language-support`.
3. Reload VS Code and open any `.qvx` source file.
4. The language indicator should show **Qorvexa**.

For a packaged install, open this folder in a terminal with the VS Code Extension Manager installed and run:

```sh
cd editors/vscode
npx --yes @vscode/vsce package
```

Then install the resulting VSIX using **Extensions → … → Install from VSIX**.

## Scope

This is syntax highlighting and editor configuration, not a language server. It does not yet provide semantic diagnostics, go-to-definition, autocomplete, refactoring or debugging.

The `.qvx` extension is provisional in the Qorvexa specification. GitHub's repository language bar uses GitHub Linguist's centrally maintained language catalog; a local VS Code extension cannot add Qorvexa to that catalog. GitHub's current contribution guidance requires substantial existing usage for a new language/extension, so the project should build real usage before proposing upstream registration. See the Qorvexa README and specification for compiler support status.

Application developers author Qorvexa source in `.qvx`. A web build may contain generated JavaScript as a browser target artifact; that does not make JavaScript the source language.
