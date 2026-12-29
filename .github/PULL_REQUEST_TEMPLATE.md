# Pull Request

## Description

Summarize the changes and link the related issue. Explain the motivation and
how this change addresses it.

Fixes #(issue number)

## Type of Change

- [ ] Bug fix (non-breaking change that fixes an issue)
- [ ] New feature (non-breaking change that adds functionality)
- [ ] Breaking change (fix or feature that changes existing public APIs or CLI behavior)
- [ ] Documentation update
- [ ] Performance improvement
- [ ] Code refactoring
- [ ] Packaging / CI / Nix change

## Scope

- [ ] `artscii-core`
- [ ] `artscii-img`
- [ ] `artscii-video`
- [ ] `artscii-cli`
- [ ] `artscii-web`
- [ ] Nix flake
- [ ] Packaging / CI
- [ ] Documentation

## Verification

Describe how you verified these changes:

- [ ] Unit / parity tests added or updated
- [ ] Manual testing performed

## Checklist

- [ ] PR title follows Conventional Commits (`feat(video):`, `fix(cli):`, `docs:`, ...)
- [ ] Branch follows `<label>/<kebab-title>` naming
- [ ] `nix develop -c just check` passes (`fmt`, `lint`, `doc`, `test`)
- [ ] `nix develop -c just deny` and `nix develop -c just audit` pass
- [ ] `nix develop -c just lint-repo` passes (`actionlint`, `markdownlint-cli2`, `nix-lint`)
- [ ] `nix flake check --keep-going` passes locally
- [ ] Documentation updated where behavior, APIs, or structure changed

## Screenshots / Benchmarks (if applicable)

Include terminal/HTML/GIF captures or before/after benchmark output when relevant.
