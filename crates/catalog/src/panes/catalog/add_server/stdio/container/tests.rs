use super::Engine::{Docker, Podman};
use super::Reach::{Apart, NoContainer, Opened};
use super::*;

/// What `command`, whose arguments hold no spaces, comes to.
fn reach(command: &str) -> Reach {
    let mut words = command.split(' ').map(str::to_owned);
    let program = words.next().unwrap();
    let args: Vec<String> = words.collect();
    Container::of(&program, &args)
        .unwrap_or_else(|| panic!("{command} is a container's"))
        .reach
}

/// By the name of its file, whatever the path and the system.
#[test]
fn docker_and_podman_are_known_by_their_files_name() {
    for (program, engine) in [
        ("docker", Some(Docker)),
        ("/usr/local/bin/docker", Some(Docker)),
        ("docker.exe", Some(Docker)),
        (
            r"C:\Program Files\Docker\Docker\resources\bin\Docker.EXE",
            Some(Docker),
        ),
        ("podman", Some(Podman)),
        ("/opt/podman/bin/podman", Some(Podman)),
        (r"C:\Podman\podman.exe", Some(Podman)),
        ("", None),
        ("npx", None),
        ("docker-compose", None),
        ("/opt/docker/start", None),
        ("docker.sh", None),
        ("mydocker", None),
    ] {
        let container = Container::of(program, &["run".into(), "notes".into()]);
        assert_eq!(container.map(|one| one.engine), engine, "{program}");
        assert_eq!(container.is_some_and(Container::apart), engine.is_some());
    }
}

/// Only a command whose every option is known to open nothing keeps the
/// server apart. All else could hand it the whole disk.
#[test]
fn a_run_command_is_apart_only_when_no_option_opens_anything() {
    for command in [
        "docker run notes",
        "docker run -i --rm notes",
        "docker container run -it notes",
        "podman run --interactive --tty --init --read-only notes",
        "podman container run --rm notes",
        // A value in the next argument, after `=`, and joined to its letter.
        "docker run --name notes-1 notes",
        "docker run --name=notes-1 notes",
        "docker run -e TOKEN=a -e LANG notes",
        "docker run -eTOKEN=a notes",
        "docker run -e=TOKEN=a notes",
        "docker run -ie TOKEN=a notes",
        "docker run -iteTOKEN=a notes",
        "docker run --env TOKEN=a --env=LANG=C --env-file .env --env-file=.env notes",
        "docker run --label a=b -l c=d --pull always --pull=never notes",
        "docker run --platform linux/amd64 --memory 1g -m 1g --cpus=2 notes",
        "docker run --entrypoint node --user 1000 -u 1000:1000 notes",
        "docker run --workdir /app -w /app --cap-drop ALL --cap-drop=ALL notes",
        "docker run --network none notes",
        "docker run --network=none notes",
        "docker run --network bridge notes",
        "docker run --network=bridge notes",
        "docker run --security-opt no-new-privileges notes",
        "docker run --security-opt=no-new-privileges:true notes",
        "docker run --rm=true -i=true notes",
        // What follows the image is the server's own.
        "docker run -i notes -v /:/host --privileged",
        "docker run -i notes --mount type=bind,source=/,target=/host",
        "docker run -i -- notes -v /:/host",
        // While it is typed, a command without its image opens nothing yet.
        "docker run",
        "docker run -i --name",
    ] {
        assert_eq!(reach(command), Apart, "{command}");
    }
    for command in [
        "docker run -v /:/host notes",
        "docker run -v=/:/host notes",
        "docker run -v/:/host notes",
        "docker run -iv /:/host notes",
        "docker run -itv/:/host notes",
        "docker run --volume /:/host notes",
        "docker run --volume=/:/host notes",
        "docker run --mount type=bind,source=/,target=/host notes",
        "docker run --mount=type=bind,source=/,target=/host notes",
        "docker run --rm --privileged notes",
        "docker run --privileged=true notes",
        "docker run --network host notes",
        "docker run --network=host notes",
        "docker run --network container:other notes",
        "docker run --network notes-net notes",
        "docker run --net host notes",
        "docker run --pid host notes",
        "docker run --device /dev/kmsg notes",
        "docker run --cap-add SYS_ADMIN notes",
        "docker run --security-opt seccomp=unconfined notes",
        "docker run --security-opt=label=disable notes",
        "docker run --volumes-from other notes",
        "docker run -p 8080:80 notes",
        "docker run -P notes",
        "docker container run -v /:/host notes",
        "podman run -v /:/host notes",
        "podman run --env-host notes",
        // Options this app doesn't know, one of them after harmless ones.
        "docker run --brand-new notes",
        "docker run --rm -i --name x --brand-new=1 notes",
        "docker run -x notes",
        "docker run - notes",
        // The names count as they are written.
        "docker run --Name x notes",
        "docker run --rm=/:/host notes",
        // An option in a value's place could be one after all.
        "docker run --name -v /:/host notes",
        "docker run --pull --privileged notes",
        "docker run -e -v /:/host notes",
    ] {
        assert_eq!(reach(command), Opened, "{command}");
    }
    for command in [
        "docker mcp gateway run",
        "docker compose run notes",
        "docker exec -i notes server",
        "docker start -ai notes",
        "docker container exec -i notes server",
        "docker container",
        "docker --context remote run notes",
        "docker Run notes",
        "podman machine start",
    ] {
        assert_eq!(reach(command), NoContainer, "{command}");
    }
    let bare = Container::of("docker", &[]).unwrap();
    assert_eq!(bare.reach, NoContainer);
    // An option and its value in one argument isn't an option of either.
    let joined = ["run", "--name notes -v /:/host", "notes"].map(String::from);
    assert_eq!(Container::of("docker", &joined).unwrap().reach, Opened);
}
