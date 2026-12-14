//go:build linux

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

package ddcutil_test

import (
	"flag"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/leinardi/monmux/internal/backend"
	"github.com/leinardi/monmux/internal/catalog"
	"github.com/leinardi/monmux/internal/policy"
)

// argvGolden is the committed argv of every planned switch, which the Rust
// port's tests read back: the byte parity of the two planners, pinned before the
// cutover. tests/testdata/argv/README.md documents the format.
const argvGolden = "../../../tests/testdata/argv/ddcutil.txt"

// argvHeader opens the golden file and says how to regenerate it.
const argvHeader = "# The argv monmux plans through ddcutil for every fixture display and every enabled input.\n" +
	"# Generated: go test ./internal/backend/ddcutil -run TestPlannedArgvMatchesTheGolden -update\n" +
	"# Format: tests/testdata/argv/README.md\n"

// update rewrites the golden file instead of comparing against it.
var update = flag.Bool("update", false, "rewrite tests/testdata/argv/ddcutil.txt")

// argvFixture is one display the golden file covers: a name for the line, and
// the EDID its connector reports.
type argvFixture struct {
	name string
	edid []byte
}

// argvFixtures are the tested LG's captured EDID and the G95NC stand-ins built
// from it, one per product code the catalog matches.
func argvFixtures(t *testing.T) []argvFixture {
	t.Helper()

	fixtures := make([]argvFixture, 0, 1+len(g95ncCodes))
	fixtures = append(fixtures, argvFixture{name: "lg-38wr85qc-w.edid", edid: edidFixture(t)})

	for _, productCode := range g95ncCodes {
		fixtures = append(fixtures, argvFixture{
			name: fmt.Sprintf("g95nc-0x%04X", productCode),
			edid: g95ncEDID(t, productCode),
		})
	}

	return fixtures
}

// plannedLines enumerates one fixture through the backend and plans every input
// the catalog enables for what it identifies, one line per planned command.
func plannedLines(t *testing.T, fixture argvFixture) []string {
	t.Helper()

	world := newWorld(t)
	write(t, filepath.Join(world.sysfs, connector, "edid"), fixture.edid, 0o644)

	lines := []string{}

	for _, display := range world.ready(t) {
		model, match := catalog.Match(display.Identity)
		if match != catalog.MatchExact {
			continue
		}

		for _, input := range model.EnabledInputs() {
			decision, err := policy.Resolve(
				[]backend.Display{display},
				policy.Request{Input: input},
			)
			if err != nil {
				continue
			}

			command, err := world.backend.Plan(decision.Display, decision.Operation)
			if err != nil {
				t.Fatalf("Plan() refused %s on %s: %v", input, fixture.name, err)
			}

			fields := append([]string{fixture.name, display.Label, input.String()}, command.Args...)
			lines = append(lines, strings.Join(fields, "\t"))
		}
	}

	return lines
}

// The Rust port must plan the same bytes: this pins them in a file both
// implementations read. Run with -update after a deliberate change to a planner
// or to the catalog, and commit the result.
func TestPlannedArgvMatchesTheGolden(t *testing.T) {
	t.Parallel()

	var rendered strings.Builder

	rendered.WriteString(argvHeader)

	for _, fixture := range argvFixtures(t) {
		for _, line := range plannedLines(t, fixture) {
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
