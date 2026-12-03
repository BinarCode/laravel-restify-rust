"""Seeds the benchmark's SQLite file as `run.sh` seeds PostgreSQL: one user, its Sanctum token and the posts.

Usage: python3 -I seed_sqlite.py <file> <token secret> <rows>. The tables are there already, from `migrate`.
"""

import hashlib
import sqlite3
import sys

path, secret, rows = sys.argv[1], sys.argv[2], int(sys.argv[3])
now = "2026-12-03 10:00:00"
database = sqlite3.connect(path)
database.execute(
    "INSERT INTO users (name, email, password, created_at, updated_at) VALUES ('Bench', 'bench@example.com', 'x', ?, ?)",
    (now, now),
)
database.execute(
    "INSERT INTO personal_access_tokens (tokenable_type, tokenable_id, name, token, abilities, created_at, updated_at) "
    "VALUES ('App\\Models\\User', 1, 'bench', ?, '[\"*\"]', ?, ?)",
    (hashlib.sha256(secret.encode()).hexdigest(), now, now),
)
database.executemany(
    "INSERT INTO posts (user_id, title, body, votes, featured, published_at, created_at, updated_at) "
    "VALUES (1, ?, ?, ?, ?, ?, ?, ?)",
    [
        (f"Post {n}", f"Some text of post {n}. " * 10, n % 100, n % 10 == 0, now if n % 2 == 0 else None, now, now)
        for n in range(1, rows + 1)
    ],
)
database.commit()
