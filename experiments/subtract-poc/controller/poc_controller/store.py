"""Account-scoped desired state and a Postgres leader lock."""

from psycopg.rows import dict_row


COMPUTERS = """
    SELECT c.id, c.account_id, c.desired_size, c.desired_state,
           c.generation, c.observed_generation, c.observed_state,
           c.observed_size, c.connection_revision, c.applied_connection_revision,
           (SELECT accepting FROM poc_control WHERE singleton) AS accepting,
           ARRAY(
               SELECT node_key
               FROM computer_devices
               WHERE computer_id = c.id AND revoked_at IS NULL
               ORDER BY node_key
           ) AS allowed_keys
    FROM computers c
"""


class StaleState(Exception):
    """The dashboard committed a newer operation."""


class Store:
    def __init__(self, connection):
        self.connection = connection

    def is_leader(self):
        return self.connection.execute(
            "SELECT pg_try_advisory_lock(769120412)"
        ).fetchone()[0]

    def ids(self):
        return self.connection.execute(
            "SELECT id FROM computers ORDER BY created_at, id"
        ).fetchall()

    def read(self, computer_id):
        with self.connection.cursor(row_factory=dict_row) as cursor:
            cursor.execute(COMPUTERS + " WHERE c.id = %s", (computer_id,))
            return cursor.fetchone()

    def expect(self, state):
        current = self.read(state["id"])
        if current is None or any(
            current[field] != state[field]
            for field in ("generation", "connection_revision", "accepting")
        ):
            raise StaleState

    def publish_gateway(self, state, address, key):
        updated = self.connection.execute(
            """
            UPDATE computers
            SET tailcat_address = %s, gateway_public_key = %s
            WHERE id = %s AND account_id = %s
              AND generation = %s AND desired_state = 'running'
              AND connection_revision = %s
              AND (SELECT accepting FROM poc_control WHERE singleton)
            """,
            (
                address,
                key,
                state["id"],
                state["account_id"],
                state["generation"],
                state["connection_revision"],
            ),
        )
        if updated.rowcount != 1:
            raise StaleState

    def report(self, state, phase, *, size=None, detail=None, gateway_applied=False):
        self.connection.execute(
            """
            UPDATE computers
            SET observed_generation = %s,
                observed_state = %s,
                observed_size = %s,
                observed_message = %s,
                applied_connection_revision = CASE
                  WHEN %s THEN connection_revision ELSE applied_connection_revision END
            WHERE id = %s AND account_id = %s AND generation = %s
              AND connection_revision = %s
              AND (SELECT accepting FROM poc_control WHERE singleton) IS NOT DISTINCT FROM %s
            """,
            (
                state["generation"],
                phase,
                size,
                detail,
                gateway_applied,
                state["id"],
                state["account_id"],
                state["generation"],
                state["connection_revision"],
                state["accepting"],
            ),
        )
