-- 初始数据库迁移
-- 创建 users 表和 devices 表

-- 用户表
CREATE TABLE IF NOT EXISTS users (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    username    VARCHAR(64) UNIQUE NOT NULL,
    password_hash VARCHAR(255) NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 设备表
CREATE TABLE IF NOT EXISTS devices (
    device_id   VARCHAR(64) PRIMARY KEY,
    user_id     UUID REFERENCES users(id) ON DELETE SET NULL,
    device_name VARCHAR(128) NOT NULL DEFAULT '',
    last_seen   TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    online      BOOLEAN NOT NULL DEFAULT FALSE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 索引：按用户查询设备
CREATE INDEX IF NOT EXISTS idx_devices_user_id ON devices(user_id);

-- 索引：查询在线设备
CREATE INDEX IF NOT EXISTS idx_devices_online ON devices(online);
