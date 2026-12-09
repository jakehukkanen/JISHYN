#!/usr/bin/env perl
# Antigravity PreToolUse gate & stamp helper for JISHYN pluginchamber checks.
# Uses Perl 5 core modules only (Digest::SHA, JSON::PP) so it runs natively on
# both stock macOS and minimal NixOS hosts without python3 or jq.
use strict;
use warnings;

use Digest::SHA ();
use File::Basename qw(basename dirname);
use File::Path qw(make_path);
use File::Spec ();
use File::Temp qw(tempdir);
use JSON::PP qw(decode_json encode_json);
use POSIX qw(strftime);

my @CODE_GATED_PREFIXES = (
    'crates/jishyn-ui/',
    'crates/jishyn/src/editor/',
    'crates/plugins/',
    'crates/jishyn-dsp/src/fx/',
    'crates/jishyn/src/params/',
);
my @CODE_GATED_EXACT = ('crates/jishyn/src/lib.rs');
my @GATED_PREFIXES   = (@CODE_GATED_PREFIXES, 'scenarios/');
my @GATED_EXACT      = @CODE_GATED_EXACT;

my $VERIFIED_STAMP = '.pluginchamber-verified';
my $BUILD_STAMP    = '.pluginchamber-inspect-built';

my %GIT_FLAGS_WITH_ARG = map { $_ => 1 } (
    '-C', '-c', '--git-dir', '--work-tree',
    '--namespace', '--super-prefix', '--config-env',
);
my %PUSH_SKIP_FLAGS = map { $_ => 1 } ('--dry-run', '-n', '--delete', '-d');
my %WRAPPER_CMDS    = map { $_ => 1 } ('env', 'command', 'exec', 'time');

sub run_git {
    my ($repo, @args) = @_;
    my $pid = open(my $fh, '-|');
    return (127, '') unless defined $pid;
    if ($pid == 0) {
        open(STDERR, '>', '/dev/null');
        exec('git', '-C', $repo, @args);
        exit 127;
    }
    binmode($fh);
    local $/;
    my $out = <$fh>;
    $out = '' unless defined $out;
    close($fh);
    my $rc = $? >> 8;
    return ($rc, $out);
}

sub resolve_repo_root {
    my ($start) = @_;
    return undef unless defined $start && -e $start;
    my ($rc, $out) = run_git($start, 'rev-parse', '--show-toplevel');
    return undef if $rc != 0;
    $out =~ s/\s+\z//;
    return length($out) ? $out : undef;
}

sub resolve_git_dir {
    my ($repo) = @_;
    my ($rc, $out) = run_git($repo, 'rev-parse', '--git-dir');
    return undef if $rc != 0;
    $out =~ s/\s+\z//;
    return undef unless length($out);
    return File::Spec->file_name_is_absolute($out)
        ? $out
        : File::Spec->rel2abs($out, $repo);
}

sub is_gated_path {
    my ($rel, $include_scenarios) = @_;
    $rel =~ s{\\}{/}g;
    my @prefixes = $include_scenarios ? @GATED_PREFIXES : @CODE_GATED_PREFIXES;
    my @exact    = $include_scenarios ? @GATED_EXACT    : @CODE_GATED_EXACT;
    for my $e (@exact)    { return 1 if $rel eq $e; }
    for my $p (@prefixes) { return 1 if index($rel, $p) == 0; }
    return 0;
}

sub compute_fingerprint {
    my ($repo, $include_scenarios) = @_;
    my @pathspecs = $include_scenarios
        ? (@GATED_PREFIXES, @GATED_EXACT)
        : (@CODE_GATED_PREFIXES, @CODE_GATED_EXACT);
    my ($rc, $out) = run_git(
        $repo, 'ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', @pathspecs
    );
    die "git ls-files failed (rc=$rc)\n" if $rc != 0;

    my %seen;
    my @rels = sort grep { length($_) && !$seen{$_}++ } split(/\0/, $out);
    my $sha = Digest::SHA->new(256);
    for my $rel (@rels) {
        my $full = File::Spec->catfile($repo, $rel);
        next unless -f $full;
        $sha->add("F\0", $rel, "\0");
        open(my $fh, '<:raw', $full) or next;
        $sha->addfile($fh);
        close($fh);
        $sha->add("\0");
    }
    return $sha->hexdigest;
}

sub utc_now_iso {
    return strftime('%Y-%m-%dT%H:%M:%SZ', gmtime());
}

sub write_json_file {
    my ($path, $obj) = @_;
    open(my $fh, '>:raw', $path) or die "Cannot write $path: $!\n";
    print $fh encode_json($obj), "\n";
    close($fh);
}

sub read_json_file {
    my ($path) = @_;
    return undef unless defined $path && -f $path;
    open(my $fh, '<:raw', $path) or return undef;
    local $/;
    my $raw = <$fh>;
    close($fh);
    my $parsed = eval { decode_json($raw) };
    return (ref($parsed) eq 'HASH') ? $parsed : undef;
}

sub write_verified_stamp {
    my ($repo, $label) = @_;
    my $gd = resolve_git_dir($repo) or die "Not a git repo: $repo\n";
    my $path = File::Spec->catfile($gd, $VERIFIED_STAMP);
    write_json_file($path, {
        fingerprint   => compute_fingerprint($repo, 1),
        command       => $label,
        timestamp_utc => utc_now_iso(),
    });
    return $path;
}

sub write_build_stamp {
    my ($repo, $target) = @_;
    my $gd = resolve_git_dir($repo) or die "Not a git repo: $repo\n";
    my $path = File::Spec->catfile($gd, $BUILD_STAMP);
    write_json_file($path, {
        code_fingerprint => compute_fingerprint($repo, 0),
        target           => $target,
        timestamp_utc    => utc_now_iso(),
    });
    return $path;
}

sub check_build_stamp_stale {
    my ($repo) = @_;
    my $gd = resolve_git_dir($repo) or return undef;
    my $data = read_json_file(File::Spec->catfile($gd, $BUILD_STAMP)) or return undef;
    my $expected = $data->{code_fingerprint} or return undef;
    my $current = compute_fingerprint($repo, 0);
    return undef if $current eq $expected;
    my $tgt = $data->{target}        // 'unknown';
    my $ts  = $data->{timestamp_utc} // 'unknown';
    return "Warning: UI/plugin code changed since the last `bundle-inspect` run "
         . "(built target `$tgt` at $ts). "
         . "Run `./scripts/dev-container.sh bundle-inspect --all` to avoid testing stale bundles.";
}

sub split_shell_commands {
    my ($cmd) = @_;
    my (@commands, @cur_cmd);
    my $cur_tok = '';
    my $in_tok  = 0;
    my $quote   = undef;
    my $n       = length($cmd);
    my $i       = 0;

    my $flush_tok = sub {
        if ($in_tok) {
            push @cur_cmd, $cur_tok;
            $cur_tok = '';
            $in_tok  = 0;
        }
    };
    my $flush_cmd = sub {
        $flush_tok->();
        if (@cur_cmd) {
            push @commands, [@cur_cmd];
            @cur_cmd = ();
        }
    };

    while ($i < $n) {
        my $ch = substr($cmd, $i, 1);
        if (defined $quote && $quote eq "'") {
            if ($ch eq "'") { $quote = undef; }
            else            { $cur_tok .= $ch; }
            $i++;
            next;
        }
        if (defined $quote && $quote eq '"') {
            if ($ch eq '\\' && $i + 1 < $n) {
                $cur_tok .= substr($cmd, $i + 1, 1);
                $i += 2;
                next;
            }
            if ($ch eq '"') { $quote = undef; }
            else            { $cur_tok .= $ch; }
            $i++;
            next;
        }

        if ($ch eq '\\' && $i + 1 < $n) {
            $in_tok = 1;
            $cur_tok .= substr($cmd, $i + 1, 1);
            $i += 2;
            next;
        }
        if ($ch eq "'" || $ch eq '"') {
            $in_tok = 1;
            $quote  = $ch;
            $i++;
            next;
        }
        if ($ch eq '#' && !$in_tok) {
            $i++ while $i < $n && substr($cmd, $i, 1) ne "\n";
            next;
        }
        if ($ch eq ' ' || $ch eq "\t" || $ch eq "\r") {
            $flush_tok->();
            $i++;
            next;
        }
        if ($ch eq ';' || $ch eq "\n" || $ch eq '(' || $ch eq ')') {
            $flush_cmd->();
            $i++;
            next;
        }
        if ($ch eq '&' || $ch eq '|') {
            $flush_cmd->();
            $i += ($i + 1 < $n && substr($cmd, $i + 1, 1) eq $ch) ? 2 : 1;
            next;
        }
        $in_tok = 1;
        $cur_tok .= $ch;
        $i++;
    }
    $flush_cmd->();
    return \@commands;
}

sub command_triggers_pr_gate {
    my ($cmd) = @_;
    my $cmds = split_shell_commands($cmd);
    for my $tokens (@$cmds) {
        my $idx = 0;
        while ($idx < @$tokens && ($tokens->[$idx] =~ /^[A-Za-z_][A-Za-z0-9_]*=/ || $WRAPPER_CMDS{$tokens->[$idx]})) {
            $idx++;
        }
        next if $idx >= @$tokens;
        my $prog = basename($tokens->[$idx]);
        my @rest = @{$tokens}[ $idx + 1 .. $#$tokens ];

        if ($prog eq 'sh' || $prog eq 'bash' || $prog eq 'zsh') {
            for (my $j = 0; $j < @rest; $j++) {
                my $tok = $rest[$j];
                if ($tok =~ /^-[^-]*c/ && $j + 1 < @rest) {
                    my $nested = command_triggers_pr_gate($rest[$j + 1]);
                    return $nested if defined $nested;
                }
            }
            next;
        }

        if ($prog eq 'gh') {
            my @non_flags = grep { !/^-/ } @rest;
            if (@non_flags >= 2 && $non_flags[0] eq 'pr' && $non_flags[1] eq 'create') {
                return 'gh pr create';
            }
            next;
        }

        if ($prog eq 'git') {
            my $j = 0;
            while ($j < @rest) {
                my $tok = $rest[$j];
                if ($GIT_FLAGS_WITH_ARG{$tok}) { $j += 2; next; }
                if ($tok =~ /^-/)              { $j += 1; next; }
                last;
            }
            if ($j < @rest && $rest[$j] eq 'push') {
                my @push_args = @rest[ $j + 1 .. $#rest ];
                my $skip = grep { $PUSH_SKIP_FLAGS{$_} || /^--delete=/ } @push_args;
                return 'git push' unless $skip;
            }
        }
    }
    return undef;
}

sub changed_gated_files {
    my ($repo) = @_;
    my %changed;

    my ($base_ref, $best_dist);
    for my $cand ('origin/main', 'main') {
        my ($rc, $mb) = run_git($repo, 'merge-base', 'HEAD', $cand);
        next if $rc != 0;
        $mb =~ s/\s+\z//;
        next unless length($mb);
        my ($crc, $cnt) = run_git($repo, 'rev-list', '--count', "$mb..HEAD");
        $cnt =~ s/\s+\z//;
        my $dist = ($crc == 0 && $cnt =~ /^\d+$/) ? int($cnt) : 1_000_000_000;
        if (!defined($best_dist) || $dist < $best_dist) {
            $best_dist = $dist;
            $base_ref  = $mb;
        }
    }

    if (defined $base_ref) {
        my ($rc, $out) = run_git($repo, 'diff', '--name-only', $base_ref, 'HEAD');
        if ($rc == 0) { $changed{$_} = 1 for grep { length } split(/\r?\n/, $out); }
    }
    for my $args (
        ['diff', '--name-only'],
        ['diff', '--cached', '--name-only'],
        ['ls-files', '--others', '--exclude-standard'],
    ) {
        my ($rc, $out) = run_git($repo, @$args);
        if ($rc == 0) { $changed{$_} = 1 for grep { length } split(/\r?\n/, $out); }
    }
    return sort grep { is_gated_path($_, 1) } keys %changed;
}

sub evaluate_hook {
    my ($payload) = @_;
    return { decision => 'allow' } unless ref($payload) eq 'HASH';
    my $tc   = (ref($payload->{toolCall}) eq 'HASH') ? $payload->{toolCall} : {};
    my $args = (ref($tc->{args}) eq 'HASH')          ? $tc->{args}          : {};
    my $cmd  = $args->{CommandLine};
    return { decision => 'allow' } unless defined($cmd) && !ref($cmd) && $cmd =~ /\S/;

    my $trigger = command_triggers_pr_gate($cmd);
    return { decision => 'allow' } unless defined $trigger;

    my @cands;
    push @cands, $payload->{cwd} if defined($payload->{cwd}) && !ref($payload->{cwd}) && length($payload->{cwd});
    if (ref($payload->{workspacePaths}) eq 'ARRAY') {
        push @cands, grep { defined($_) && !ref($_) && length($_) } @{$payload->{workspacePaths}};
    }
    push @cands, dirname(dirname(dirname(File::Spec->rel2abs(__FILE__))));

    my $repo;
    for my $c (@cands) {
        $repo = resolve_repo_root($c);
        last if defined $repo;
    }
    return { decision => 'allow' } unless defined $repo;

    my @gated = changed_gated_files($repo);
    return { decision => 'allow' } unless @gated;

    my $current_fp   = compute_fingerprint($repo, 1);
    my $gd           = resolve_git_dir($repo);
    my $stamp_status = 'missing';
    if (defined $gd) {
        my $sp = File::Spec->catfile($gd, $VERIFIED_STAMP);
        if (-f $sp) {
            my $data = read_json_file($sp);
            if ($data) {
                return { decision => 'allow' }
                    if defined($data->{fingerprint}) && $data->{fingerprint} eq $current_fp;
                my $ts  = $data->{timestamp_utc} // 'unknown';
                my $cmd_l = $data->{command}     // 'unknown';
                $stamp_status = "stale (last passed $ts via $cmd_l)";
            } else {
                $stamp_status = 'unreadable';
            }
        }
    }

    my @shown   = @gated[ 0 .. ($#gated < 4 ? $#gated : 4) ];
    my $preview = join(', ', @shown);
    $preview .= ' (+' . (@gated - 5) . ' more)' if @gated > 5;

    return {
        decision => 'force_ask',
        reason   => "pluginchamber verification gate ($trigger): UI/plugin files changed ($preview), "
                  . "and the verification stamp is $stamp_status. "
                  . "Run `./scripts/dev-container.sh bundle-inspect --all && ./scripts/dev-container.sh chamber-scenarios` "
                  . "(macOS preview.rs is not a substitute), or approve explicitly to skip.",
    };
}

sub run_self_test {
    my $ok = sub {
        my ($cond, $msg) = @_;
        die "FAIL: $msg\n" unless $cond;
    };

    $ok->((command_triggers_pr_gate('gh pr create --base main --title test') // '') eq 'gh pr create', 'gh pr create');
    $ok->((command_triggers_pr_gate('git push -u origin feat/foo') // '') eq 'git push', 'git push');
    $ok->((command_triggers_pr_gate('git -C /tmp/repo push origin HEAD') // '') eq 'git push', 'git -C push');
    $ok->((command_triggers_pr_gate("git add . && git commit -m 'msg' && git push") // '') eq 'git push', 'compound push');
    $ok->((command_triggers_pr_gate('bash -lc "gh pr create --fill"') // '') eq 'gh pr create', 'nested bash -lc');
    $ok->(!defined(command_triggers_pr_gate('git commit -m "fix gh pr create and git push"')), 'quoted commit msg');
    $ok->(!defined(command_triggers_pr_gate('git push origin --delete feat/old')), 'git push --delete');
    $ok->(!defined(command_triggers_pr_gate('git push --dry-run origin feat/foo')), 'git push --dry-run');
    $ok->(!defined(command_triggers_pr_gate('gh pr view 99 --json title')), 'gh pr view');
    $ok->(!defined(command_triggers_pr_gate('gh pr merge 99 --merge')), 'gh pr merge');
    $ok->(!defined(command_triggers_pr_gate('cargo test --workspace')), 'cargo test');

    my $tmp  = tempdir(CLEANUP => 1);
    my $repo = File::Spec->catdir($tmp, 'repo');
    make_path(File::Spec->catdir($repo, 'crates', 'jishyn-ui', 'src'));
    make_path(File::Spec->catdir($repo, 'scenarios'));

    local $ENV{GIT_AUTHOR_NAME}     = 'Test';
    local $ENV{GIT_AUTHOR_EMAIL}    = 'test@example.com';
    local $ENV{GIT_COMMITTER_NAME}  = 'Test';
    local $ENV{GIT_COMMITTER_EMAIL} = 'test@example.com';

    my $git = sub {
        my ($dir, @a) = @_;
        my ($rc, $out) = run_git($dir, @a);
        die "git @a failed (rc=$rc): $out\n" if $rc != 0;
    };
    my $write = sub {
        my ($p, $s) = @_;
        open(my $f, '>:raw', $p) or die "write $p: $!";
        print $f $s;
        close($f);
    };

    $git->($repo, 'init', '-b', 'main');
    $write->(File::Spec->catfile($repo, 'README.md'), "init\n");
    $write->(File::Spec->catfile($repo, 'crates/jishyn-ui/src/lib.rs'), "// ui v1\n");
    $write->(File::Spec->catfile($repo, 'scenarios/s.toml'), "name = 's'\n");
    $git->($repo, 'add', '-A');
    $git->($repo, 'commit', '-m', 'initial');

    # Docs-only branch -> allow
    $git->($repo, 'checkout', '-b', 'docs-only');
    $write->(File::Spec->catfile($repo, 'README.md'), "docs\n");
    $git->($repo, 'add', 'README.md');
    $git->($repo, 'commit', '-m', 'docs');
    my $res = evaluate_hook({ cwd => $repo, toolCall => { args => { CommandLine => 'gh pr create --fill' } } });
    $ok->($res->{decision} eq 'allow', 'docs-only allow');

    # Edit UI file -> force_ask (missing stamp)
    $write->(File::Spec->catfile($repo, 'crates/jishyn-ui/src/lib.rs'), "// ui v2\n");
    $res = evaluate_hook({ cwd => $repo, toolCall => { args => { CommandLine => 'git push -u origin docs-only' } } });
    $ok->($res->{decision} eq 'force_ask' && $res->{reason} =~ /missing/, 'missing stamp force_ask');

    # Build stamp staleness
    write_build_stamp($repo, '--all');
    $ok->(!defined(check_build_stamp_stale($repo)), 'fresh build stamp');
    $write->(File::Spec->catfile($repo, 'crates/jishyn-ui/src/lib.rs'), "// ui v3\n");
    $ok->(defined(check_build_stamp_stale($repo)), 'stale build stamp');

    # Stamp BEFORE git commit -> stays valid AFTER commit + doc edit
    write_verified_stamp($repo, 'chamber-scenarios');
    $write->(File::Spec->catfile($repo, 'README.md'), "docs 2\n");
    $git->($repo, 'add', '-A');
    $git->($repo, 'commit', '-m', 'ui v3 + docs');
    $res = evaluate_hook({ cwd => $repo, toolCall => { args => { CommandLine => 'gh pr create --fill' } } });
    $ok->($res->{decision} eq 'allow', 'stamp survives git commit');

    # Edit UI after stamp -> stale force_ask
    $write->(File::Spec->catfile($repo, 'crates/jishyn-ui/src/lib.rs'), "// ui v4\n");
    $res = evaluate_hook({ cwd => $repo, toolCall => { args => { CommandLine => 'gh pr create --fill' } } });
    $ok->($res->{decision} eq 'force_ask' && $res->{reason} =~ /stale/, 'stale stamp force_ask');

    # Worktree test (.git is a file)
    my $wt = File::Spec->catdir($tmp, 'wt');
    $git->($repo, 'worktree', 'add', '-b', 'wt-branch', $wt, 'main');
    $write->(File::Spec->catfile($wt, 'crates/jishyn-ui/src/lib.rs'), "// wt ui\n");
    $res = evaluate_hook({ cwd => $wt, toolCall => { args => { CommandLine => 'git push origin wt-branch' } } });
    $ok->($res->{decision} eq 'force_ask', 'worktree force_ask');
    my $sp = write_verified_stamp($wt, 'chamber-scenarios');
    $ok->(-f $sp, 'worktree stamp file created');
    $res = evaluate_hook({ cwd => $wt, toolCall => { args => { CommandLine => 'git push origin wt-branch' } } });
    $ok->($res->{decision} eq 'allow', 'worktree allow after stamp');

    print "pluginchamber_pr_gate.pl self-test: ALL PASSED\n";
    return 0;
}

if (@ARGV >= 1 && $ARGV[0] eq '--self-test') {
    exit run_self_test();
}
if (@ARGV >= 2 && $ARGV[0] eq '--write-stamp') {
    my $repo = resolve_repo_root($ARGV[1]);
    write_verified_stamp($repo, $ARGV[2] // 'chamber-scenarios') if defined $repo;
    exit 0;
}
if (@ARGV >= 2 && $ARGV[0] eq '--write-build-stamp') {
    my $repo = resolve_repo_root($ARGV[1]);
    write_build_stamp($repo, $ARGV[2] // 'jishyn') if defined $repo;
    exit 0;
}
if (@ARGV >= 2 && $ARGV[0] eq '--check-build-stamp') {
    my $repo = resolve_repo_root($ARGV[1]);
    if (defined $repo) {
        my $warn = check_build_stamp_stale($repo);
        print STDERR "$warn\n" if defined $warn;
    }
    exit 0;
}

local $/;
my $raw = <STDIN>;
my $payload = (defined $raw && $raw =~ /\S/) ? eval { decode_json($raw) } : {};
my $result  = evaluate_hook(ref($payload) eq 'HASH' ? $payload : {});
print encode_json($result), "\n";
exit 0;
