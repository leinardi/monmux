/*
 * Copyright 2026 Roberto Leinardi.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     https://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

package m1ddc

import (
	"flag"
	"os"
	"strings"
	"testing"

	"github.com/leinardi/monmux/internal/backend"
	"github.com/leinardi/monmux/internal/catalog"
	"github.com/leinardi/monmux/internal/policy"
)

// argvGolden is the committed argv of every planned switch, which the Rust
// port's tests read back: the byte parity of the two planners, pinned before the
// cutover. tests/testdata/argv/README.md documents the format.
const argvGolden = "../../../tests/testdata/argv/m1ddc.txt"

// argvHeader opens the golden file and says how to regenerate it.
const argvHeader = "# The argv monmux plans through m1ddc for every fixture display and every enabled input.\n" +
	"# Generated: go test ./internal/backend/m1ddc -run TestPlannedArgvMatchesTheGolden -update\n" +
	"# Format: tests/testdata/argv/README.md\n"

// argvFixtures are the display-list captures that list a display. The capture of
// a Mac with nothing attached lists none, so it plans nothing.
var argvFixtures = []string{
	"display-list-detailed.txt",
	"display-list-built-in-h16g.txt",
	"display-list-built-in-t600x.txt",
}

// argvBinary stands in for the path Preflight resolved. The golden file leaves
// the path out, because it depends on the machine, so any absolute path does.
const argvBinary = "/usr/local/bin/m1ddc"

// update rewrites the golden file instead of comparing against it.
var update = flag.Bool("update", false, "rewrite tests/testdata/argv/m1ddc.txt")

// plannedLines parses one capture and plans every input the catalog enables for
// each display it identifies, one line per planned command.
func plannedLines(t *testing.T, name string) []string {
	t.Helper()

	raw, err := os.ReadFile("testdata/" + name)
	if err != nil {
		t.Fatalf("reading %s: %v", name, err)
	}

	records, err := parseDisplayList(string(raw))
	if err != nil {
		t.Fatalf("parsing %s: %v", name, err)
	}

	lines := []string{}

	for index := range records {
		known := &records[index]

		model, match := catalog.Match(known.display.Identity)
		if match != catalog.MatchExact {
			continue
		}

		for _, input := range model.EnabledInputs() {
			decision, err := policy.Resolve(
				[]backend.Display{known.display},
				policy.Request{Input: input},
			)
			if err != nil {
				continue
			}

			command, err := planFor(argvBinary, known, decision.Operation)
			if err != nil {
				t.Fatalf("planFor() refused %s on %s: %v", input, name, err)
			}

			fields := append([]string{name, known.display.Label, input.String()}, command.Args...)
			lines = append(lines, strings.Join(fields, "\t"))
		}
	}

	return lines
}

// The Rust port must plan the same bytes: this pins them in a file both
// implementations read. Run with -update after a deliberate change to the
// planner or to the catalog, and commit the result.
func TestPlannedArgvMatchesTheGolden(t *testing.T) {
	t.Parallel()

	var rendered strings.Builder

	rendered.WriteString(argvHeader)

	for _, name := range argvFixtures {
		for _, line := range plannedLines(t, name) {
			rendered.WriteString(line + "\n")
		}
	}

	if *update {
		err := os.WriteFile(argvGolden, []byte(rendered.String()), 0o600)
		if err != nil {
			t.Fatalf("writing %s: %v", argvGolden, err)
		}

		return
	}

	committed, err := os.ReadFile(argvGolden)
	if err != nil {
		t.Fatalf("reading %s: %v", argvGolden, err)
	}

	if string(committed) != rendered.String() {
		t.Errorf("%s is stale; rerun with -update. Planned:\n%s", argvGolden, rendered.String())
	}
}
