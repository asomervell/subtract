"""Run the single-writer Computer controller."""

import logging
import os
import signal
import subprocess
from threading import Event

import psycopg
from kubernetes.dynamic.exceptions import DynamicApiError
from urllib3.exceptions import HTTPError

from .kube import Kube, OwnershipError
from .reconcile import Reconciler, Settings
from .store import StaleState, Store


LOG = logging.getLogger(__name__)


def tick(store, reconciler, stopped):
    for (computer_id,) in store.ids():
        if stopped.is_set():
            return
        state = store.read(computer_id)
        if state is None:
            continue
        try:
            reconciler.reconcile(state)
        except StaleState:
            LOG.info("reconcile superseded computer=%s", computer_id)
        except OwnershipError as error:
            LOG.error("reconcile refused computer=%s reason=%s", computer_id, error)
            store.report(state, "error", detail="The Computer resources need an operator’s review")
        except (DynamicApiError, HTTPError, ValueError, subprocess.SubprocessError) as error:
            # API errors or subprocess exceptions can include secret data.
            LOG.warning(
                "reconcile retrying computer=%s error=%s status=%s",
                computer_id, type(error).__name__, getattr(error, "status", None),
            )


def main():
    logging.basicConfig(
        level=logging.INFO,
        format="%(asctime)s %(levelname)s %(message)s",
    )
    db_url = os.environ["DATABASE_URL"]
    settings = Settings.from_env()
    stopped = Event()
    signal.signal(signal.SIGTERM, lambda *_: stopped.set())
    signal.signal(signal.SIGINT, lambda *_: stopped.set())
    kube = Kube()
    while not stopped.is_set():
        try:
            with psycopg.connect(db_url, connect_timeout=5, autocommit=True) as connection:
                store = Store(connection)
                if not store.is_leader():
                    stopped.wait(5)
                    continue
                LOG.info("acquired Computer controller writer lock")
                reconciler = Reconciler(kube, store, settings)
                while not stopped.is_set():
                    tick(store, reconciler, stopped)
                    stopped.wait(2)
        except psycopg.Error as error:
            # Do not log server connection details.
            LOG.warning("database operation failed error=%s sqlstate=%s",
                        type(error).__name__, error.sqlstate)
            stopped.wait(5)


if __name__ == "__main__":
    main()
