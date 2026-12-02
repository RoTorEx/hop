# AGENTS.md

This file should be a router, not an encyclopedia.

## Rule priority

1. Application/platform rules and hard safety/security/boundary constraints
2. Current user instruction
3. Project truth docs
4. General best practices

## Project routing

- For product behavior or domain logic, read `BUSINESS.md` and only the relevant
  module from `business/*`.
- Run `make check` and `make version` for development checks. See the Release Flow
  section of `README.md` for the project’s release procedure.
