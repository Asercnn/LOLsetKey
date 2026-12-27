<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import type UserInfo from './interface/UserInfo'

interface Source { file: string; count: number; game_count: number; supplemented: number; warnings: string[] }
interface Result { ward: string | null; voice: boolean; matched: number; keys: number; game: number; local: number; skipped: string[] }

const user = ref<UserInfo>()
const source = ref<Source>()
const dev = import.meta.env.DEV
const confirmBackup = ref(false)
const saving = ref(false)
const busy = ref(false)
const message = ref('')
const failed = ref(false)
const skipped = ref<string[]>([])
const needsAdmin = ref(false)
const fileError = ref('')

async function readSource() {
  source.value = undefined
  fileError.value = ''
  try {
    source.value = await invoke<Source>('sync_source')
  } catch (e) {
    fileError.value = String(e)
  }
}

async function run(action: 'refresh' | 'sync' | 'restart' | 'backup') {
  if (busy.value) return
  confirmBackup.value = false
  saving.value = action === 'backup'
  busy.value = true
  message.value = ''
  skipped.value = []
  failed.value = false
  try {
    if (action === 'restart') {
      await invoke('restart_for_client')
    } else if (action === 'refresh') {
      needsAdmin.value = false
      user.value = undefined
      await readSource()
      user.value = await invoke<UserInfo>('player')
    } else if (action === 'backup' && user.value) {
      source.value = await invoke<Source>('backup_settings', { id: user.value.id })
      fileError.value = ''
      message.value = '已备份 ' + source.value.count + ' 项按键和 ' + source.value.game_count + ' 项游戏设置'
      if (source.value.supplemented) message.value += '，其中 ' + source.value.supplemented + ' 项按键来自本机文件'
      skipped.value = source.value.warnings || []
    } else if (action === 'sync' && source.value) {
      const result = await invoke<Result>('sync_settings', { id: user.value?.id ?? null, file: source.value.file })
      const summary: string[] = []
      if (source.value.count) summary.push('文件已核对 ' + source.value.count + ' 项按键，更新 ' + result.keys + ' 项')
      if (result.game) summary.push('已更新 ' + result.game + ' 项游戏设置')
      if (result.local) summary.push('已补齐 ' + result.local + ' 项画面设置')
      message.value = summary.join('。') || '已匹配的设置无变化'
      if (result.ward != null) message.value += '。这里有敌方眼位已核对 ' + (result.ward || '未绑定')
      if (result.voice) message.value += '。已清除语音配置中的冲突键'
      if (!result.matched && result.skipped.length) message.value = '本次没有可确认的设置'
      skipped.value = result.skipped
      await readSource()
    }
  } catch (e) {
    if (String(e) === 'LCU_ADMIN_REQUIRED') {
      needsAdmin.value = true
      user.value = undefined
    } else {
      const offline = action === 'refresh' && source.value?.count && String(e).includes('未检测到客户端')
      message.value = offline ? '未登录时可直接恢复本机按键，登录后可同步其他设置。' : String(e)
      failed.value = !offline
    }
  } finally {
    busy.value = false
  }
}
onMounted(() => run('refresh'))
</script>

<template>
  <main>
    <header>
      <div>
        <small>LEAGUE OF LEGENDS</small>
        <h1>配置同步</h1>
      </div>
      <div class="identity">
        <div class="portrait">
          <img v-if="user?.icon" :src="user.icon" alt="玩家头像" @error="user.icon = null" />
          <span v-else>{{ user?.name.slice(0,1) || '—' }}</span>
        </div>
        <div><b>{{ user?.name || (busy ? '正在连接…' : '未连接') }}</b>
          <small>{{ user ? '当前玩家' : '英雄联盟客户端' }}</small>
        </div>
        <button :disabled="busy" @click="run('refresh')">刷新</button>
      </div>
    </header>
    <article class="sync">
      <template v-if="needsAdmin">
        <h2>客户端正以管理员权限运行</h2>
        <p>可用普通权限重新启动 WeGame 和游戏，或经 Windows 授权重启工具。</p>
        <button v-if="!dev" class="gold" :disabled="busy" @click="run('restart')">以管理员身份重启工具</button>
        <p v-else>开发模式下请使用正式版 EXE 进行连接。</p>
      </template>
      <template v-if="!needsAdmin || source?.count">
        <small>本机文件改键 · EXE 同目录方案</small>
        <h2>{{ source?.file || (busy ? '正在读取…' : '尚无可用配置') }}</h2>
        <p v-if="source">{{ source.count }} 项按键 · {{ source.game_count }} 项游戏设置
          <strong v-if="!source.game_count">（仅按键）</strong>
          <strong v-else-if="!source.count">（不含按键）</strong> · {{ user ? '应用到 ' + user.name : '未连接时仅写本机按键' }}</p>
        <p v-else>{{ fileError }}</p>
        <button class="gold sync-button" :disabled="busy || !source || (!user && !source.count) || confirmBackup" @click="run('sync')">
          {{ busy && !saving ? '正在同步…' : user ? '一键同步配置' : '仅同步本机按键' }}
        </button>
        <div v-if="confirmBackup" class="backup">
          <span>保存当前账号配置到 settings.json？同名方案将被覆盖。</span>
          <button @click="confirmBackup = false">取消</button>
          <button @click="run('backup')">确认覆盖</button>
        </div>
        <button v-else-if="user" class="backup" :disabled="busy || !user"
          @click="source?.file === 'settings.json' || !source ? (confirmBackup = true) : run('backup')">
          {{ saving && busy ? '正在备份…' : '备份当前账号配置' }}
        </button>
      </template>
      <p role="status" :class="{failed}">{{ message }}</p>
      <p v-if="skipped.some(item => item.includes('这里有敌方眼位'))" class="failed">
        {{ skipped.find(item => item.includes('这里有敌方眼位')) }}
      </p>
      <details v-if="skipped.length">
        <summary>{{ skipped.length }} 项跳过或未确认，展开查看原因</summary>
        <div>{{ skipped.join('、') }}</div>
      </details>
    </article>
  </main>
</template>
<style src="./style.css"></style>
