BEGIN;

CREATE TABLE IF NOT EXISTS accounts (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    google_subject text NOT NULL UNIQUE,
    email text NOT NULL,
    stripe_customer_id text UNIQUE,
    stripe_subscription_status text,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS computers (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    account_id uuid NOT NULL REFERENCES accounts(id),
    create_nonce uuid,
    name text NOT NULL CHECK (length(name) BETWEEN 1 AND 64),
    desired_size text NOT NULL CHECK (desired_size IN ('small', 'large')),
    desired_state text NOT NULL DEFAULT 'running' CHECK (desired_state IN ('running', 'stopped')),
    generation bigint NOT NULL DEFAULT 1 CHECK (generation >= 1),
    observed_generation bigint NOT NULL DEFAULT 0,
    observed_state text NOT NULL DEFAULT 'pending'
        CHECK (observed_state IN ('pending', 'waiting_capacity', 'starting', 'running',
                                    'stopping', 'stopped', 'resizing', 'error')),
    observed_size text CHECK (observed_size IN ('small', 'large')),
    observed_message text,
    tailcat_address text,
    gateway_public_key text CHECK (gateway_public_key ~ '^nodekey:[0-9a-f]{64}$'),
    connection_revision bigint NOT NULL DEFAULT 0 CHECK (connection_revision >= 0),
    applied_connection_revision bigint NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (account_id, create_nonce)
);

CREATE TABLE IF NOT EXISTS computer_devices (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    computer_id uuid NOT NULL REFERENCES computers(id) ON DELETE CASCADE,
    node_key text NOT NULL CHECK (node_key ~ '^nodekey:[0-9a-f]{64}$'),
    revision bigint NOT NULL CHECK (revision > 0),
    revoked_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (computer_id, node_key)
);
CREATE INDEX IF NOT EXISTS computer_devices_active_key ON computer_devices(node_key)
    WHERE revoked_at IS NULL;

CREATE TABLE IF NOT EXISTS stripe_events (
    id text PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS sessions (
    id varchar(255) PRIMARY KEY,
    user_id bigint,
    ip_address varchar(45),
    user_agent text,
    payload text NOT NULL,
    last_activity timestamptz NOT NULL
);
CREATE INDEX IF NOT EXISTS sessions_last_activity ON sessions(last_activity);

CREATE TABLE IF NOT EXISTS poc_control (
    singleton boolean PRIMARY KEY CHECK (singleton),
    accepting boolean NOT NULL
);
INSERT INTO poc_control VALUES (true, true) ON CONFLICT DO NOTHING;

CREATE OR REPLACE FUNCTION subtract_accepting() RETURNS boolean
    LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog
    AS 'SELECT accepting FROM public.poc_control WHERE singleton FOR SHARE';
REVOKE ALL ON FUNCTION subtract_accepting() FROM PUBLIC;

CREATE OR REPLACE VIEW active_relay_nodes WITH (security_barrier = true) AS
    SELECT gateway_public_key AS node_key
        FROM computers WHERE gateway_public_key IS NOT NULL AND desired_state = 'running'
        AND (SELECT accepting FROM poc_control WHERE singleton)
    UNION
    SELECT d.node_key FROM computer_devices d JOIN computers c ON c.id = d.computer_id
        WHERE d.revoked_at IS NULL AND c.desired_state = 'running'
        AND (SELECT accepting FROM poc_control WHERE singleton);

DO $roles$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'subtract_dashboard') THEN
        CREATE ROLE subtract_dashboard NOLOGIN;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'subtract_controller') THEN
        CREATE ROLE subtract_controller NOLOGIN;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'subtract_relay') THEN
        CREATE ROLE subtract_relay NOLOGIN;
    END IF;
END
$roles$;

GRANT USAGE ON SCHEMA public TO subtract_dashboard, subtract_controller, subtract_relay;
GRANT SELECT, INSERT, UPDATE ON accounts, computer_devices, stripe_events TO subtract_dashboard;
GRANT SELECT, INSERT ON computers TO subtract_dashboard;
GRANT UPDATE (name, desired_size, desired_state, generation, connection_revision)
    ON computers TO subtract_dashboard;
GRANT SELECT, INSERT, UPDATE, DELETE ON sessions TO subtract_dashboard;
GRANT SELECT ON poc_control TO subtract_dashboard, subtract_controller;
GRANT EXECUTE ON FUNCTION subtract_accepting() TO subtract_dashboard;
GRANT SELECT ON accounts, computers, computer_devices TO subtract_controller;
GRANT UPDATE (observed_generation, observed_state, observed_size, observed_message, tailcat_address,
              gateway_public_key, applied_connection_revision) ON computers TO subtract_controller;
GRANT SELECT ON active_relay_nodes TO subtract_relay;

COMMIT;
