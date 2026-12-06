// Command pioneers-mc is a lightweight Minecraft launcher.
package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"os/signal"
	"strings"
	"syscall"
	"text/tabwriter"
	"time"

	"pioneers-mc/eula"
	"pioneers-mc/internal/core"
	"pioneers-mc/internal/installer"
	"pioneers-mc/internal/instance"
	"pioneers-mc/internal/launcher"
	"pioneers-mc/internal/task"
	"pioneers-mc/internal/ui"
)

const usage = `Pioneers MC - a lightweight Minecraft launcher

Usage: pioneers-mc [--home DIR] <command> [options]

  ui [--port N] [--no-browser]   open the launcher window (default command)
  install [--dir D] [--accept-eula] [--no-shortcuts]
                                 install the launcher (shows the EULA)
  uninstall [--dir D] [--purge]  remove the launcher
  list                           list instances
  create <name> --mc VER [--loader fabric|forge|neoforge] [--loader-version V] [--memory MB] [--no-client]
  launch <instance>              install what is missing and start the game
  prepare <instance>             download everything without starting the game
  delete <instance>              delete an instance
  versions [--all]               list Minecraft versions
  loaders <mc-version>           list mod loader builds for a Minecraft version
  eula [accept]                  show the EULA / accept it non-interactively
  version                        print the launcher version

Data lives in $PIONEERS_HOME or an OS default (see 'pioneers-mc version').`

func main() {
	args := os.Args[1:]
	home := ""
	for len(args) > 0 && (args[0] == "--home" || strings.HasPrefix(args[0], "--home=")) {
		if args[0] == "--home" {
			if len(args) < 2 {
				die(errors.New("--home needs a directory"))
			}
			home, args = args[1], args[2:]
		} else {
			home, args = strings.TrimPrefix(args[0], "--home="), args[1:]
		}
	}
	if home == "" {
		home = core.DefaultRoot()
	}
	cmd := "ui"
	if len(args) > 0 {
		cmd, args = args[0], args[1:]
	}
	if err := run(home, cmd, args); err != nil {
		die(err)
	}
}

func die(err error) {
	fmt.Fprintln(os.Stderr, "error:", err)
	os.Exit(1)
}

func run(home, cmd string, args []string) error {
	fs := flag.NewFlagSet(cmd, flag.ContinueOnError)
	fs.SetOutput(io.Discard)
	fail := func(err error) error {
		if err != nil && !errors.Is(err, flag.ErrHelp) {
			return err
		}
		fmt.Fprintln(os.Stderr, usage)
		return nil
	}
	switch cmd {
	case "help", "-h", "--help":
		fmt.Println(usage)
		return nil
	case "version", "--version":
		fmt.Printf("pioneers-mc %s\ndata: %s\n", core.Version, home)
		return nil

	case "install":
		dir := fs.String("dir", "", "install directory")
		accept := fs.Bool("accept-eula", false, "accept the EULA without asking")
		noSC := fs.Bool("no-shortcuts", false, "do not create shortcuts")
		if err := fs.Parse(args); err != nil {
			return fail(err)
		}
		_, err := installer.Install(installer.Options{Dir: *dir, DataRoot: home, AcceptEULA: *accept, NoShortcuts: *noSC, Interactive: true})
		return err
	case "uninstall":
		dir := fs.String("dir", "", "install directory")
		purge := fs.Bool("purge", false, "also delete instances, worlds and Java runtimes")
		if err := fs.Parse(args); err != nil {
			return fail(err)
		}
		return installer.Uninstall(installer.Options{Dir: *dir, DataRoot: home, Purge: *purge})
	case "eula":
		if len(args) > 0 && args[0] == "accept" {
			fmt.Println(eula.Text)
			if err := eula.Accept(home); err != nil {
				return err
			}
			fmt.Println("EULA accepted.")
			return nil
		}
		fmt.Println(eula.Text)
		fmt.Printf("Accepted: %v (run 'pioneers-mc eula accept' to accept)\n", eula.Accepted(home))
		return nil
	}

	// Everything below needs the EULA. The window (`ui`) asks for it itself,
	// so a double-clicked launcher with no terminal still works.
	if cmd != "ui" {
		if err := installer.RequireEULA(installer.Options{DataRoot: home, Interactive: true}); err != nil {
			return err
		}
	}
	l, err := launcher.New(core.NewDirs(home), core.DefaultEndpoints())
	if err != nil {
		return err
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	switch cmd {
	case "ui":
		port := fs.Int("port", 0, "port (default: random)")
		noBrowser := fs.Bool("no-browser", false, "do not open a window")
		keep := fs.Bool("keep-running", false, "keep serving after the window is closed")
		if err := fs.Parse(args); err != nil {
			return fail(err)
		}
		o := ui.Options{Port: *port, NoBrowser: *noBrowser, Ready: func(u string) {
			fmt.Println("Pioneers MC is running. Open:", u)
		}}
		if !*keep && !*noBrowser {
			o.Idle = 3 * time.Minute // browsers throttle hidden tabs hard; be generous
		}
		return ui.Run(ctx, l, o)

	case "list":
		tw := tabwriter.NewWriter(os.Stdout, 0, 4, 2, ' ', 0)
		fmt.Fprintln(tw, "ID\tNAME\tMINECRAFT\tLOADER\tMEMORY")
		for _, in := range l.Store.List() {
			ld := "vanilla"
			if in.Loader != "" {
				ld = in.Loader + " " + in.LoaderVersion
			}
			fmt.Fprintf(tw, "%s\t%s\t%s\t%s\t%d MB\n", in.ID, in.Name, in.MCVersion, ld, in.MemoryMB)
		}
		return tw.Flush()

	case "create":
		if len(args) == 0 || strings.HasPrefix(args[0], "-") {
			return errors.New("usage: create <name> --mc VERSION [--loader L] [--loader-version V] [--memory MB] [--no-client]")
		}
		name := args[0]
		mcv := fs.String("mc", "", "Minecraft version")
		ld := fs.String("loader", "", "fabric, forge or neoforge")
		lv := fs.String("loader-version", "", "loader build (default: recommended)")
		mem := fs.Int("memory", 0, "max memory in MB")
		noClient := fs.Bool("no-client", false, "do not install the Pioneers client (coloured lighting mods)")
		if err := fs.Parse(args[1:]); err != nil {
			return fail(err)
		}
		useClient := !*noClient
		in := &instance.Instance{Name: name, MCVersion: *mcv, Loader: *ld, LoaderVersion: *lv, MemoryMB: *mem, Client: &useClient}
		if err := l.NewInstance(ctx, in); err != nil {
			return err
		}
		fmt.Printf("Created instance %q (%s)\n", in.Name, in.ID)
		return nil

	case "launch", "prepare":
		if len(args) != 1 {
			return fmt.Errorf("usage: %s <instance>", cmd)
		}
		t, _, err := l.Start(args[0], cmd == "launch")
		if err != nil {
			return err
		}
		return follow(ctx, t)

	case "delete":
		if len(args) != 1 {
			return errors.New("usage: delete <instance>")
		}
		in, err := l.Store.Find(args[0])
		if err != nil {
			return err
		}
		return l.Store.Delete(in.ID)

	case "versions":
		all := fs.Bool("all", false, "include snapshots and every old version")
		if err := fs.Parse(args); err != nil {
			return fail(err)
		}
		vs, err := l.Versions(ctx, *all)
		if err != nil {
			return err
		}
		for _, v := range vs {
			mark := ""
			if v.Supported {
				mark = "  (supported)"
			}
			fmt.Printf("%-16s %s%s\n", v.ID, v.Type, mark)
		}
		return nil

	case "loaders":
		if len(args) != 1 {
			return errors.New("usage: loaders <minecraft-version>")
		}
		for _, k := range []string{"fabric", "forge", "neoforge"} {
			r := l.LoaderOptions(ctx, args[0])[k]
			switch {
			case r.Error != "":
				fmt.Printf("%-9s error: %s\n", k, r.Error)
			case len(r.Versions) == 0:
				fmt.Printf("%-9s not available for %s\n", k, args[0])
			default:
				n := min(5, len(r.Versions))
				var s []string
				for _, v := range r.Versions[:n] {
					if v.Recommended {
						v.Version += "*"
					}
					s = append(s, v.Version)
				}
				fmt.Printf("%-9s %s (%d builds, * = recommended)\n", k, strings.Join(s, ", "), len(r.Versions))
			}
		}
		return nil
	}
	fmt.Fprintf(os.Stderr, "unknown command %q\n\n%s\n", cmd, usage)
	os.Exit(2)
	return nil
}

// follow prints a task's log until it finishes; Ctrl-C stops the game.
func follow(ctx context.Context, t *task.Task) error {
	next := 0
	stopped := false
	for {
		sn := t.Snapshot(next)
		for _, l := range sn.Lines {
			fmt.Println(l)
		}
		next = sn.Next
		if sn.State == task.Done {
			return nil
		}
		if sn.State == task.Failed {
			return errors.New(sn.Error)
		}
		select {
		case <-ctx.Done():
			if !stopped {
				stopped = true
				t.Kill()
			}
		case <-time.After(200 * time.Millisecond):
		}
	}
}
