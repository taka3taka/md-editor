import { useState, useEffect, useCallback, useRef } from 'react';
import { Tab } from '../types/tab';
import { desktopApi } from '../api/desktopApi';
import { contentAfterBot, knowBotFile } from '../utils/botFiles';
import { detectFileChange } from '../utils/fileChangeDetection';

interface UseFileChangeDetectionParams {
  tabs: Tab[];
  activeTab: Tab | null;
  isInitialized: boolean;
  reloadTabContent: (tabId: string, content: string) => void;
  updateTabFileHash: (tabId: string, hashInfo: { hash: string; modified_time: number; file_size: number }) => void;
  setTabModified: (tabId: string, isModified: boolean) => void;
  setActiveTab: (tabId: string) => void;
}

export const useFileChangeDetection = ({
  tabs,
  activeTab,
  isInitialized,
  reloadTabContent,
  updateTabFileHash,
  setTabModified,
  setActiveTab,
}: UseFileChangeDetectionParams) => {
  const [fileChangeDialog, setFileChangeDialog] = useState<{
    open: boolean;
    fileName: string;
    onReload: () => void;
    onCancel: () => void;
  }>({
    open: false,
    fileName: '',
    onReload: () => {},
    onCancel: () => {},
  });

  // File change detection event listener
  useEffect(() => {
    const handleFileChangeDetected = (event: Event) => {
      const customEvent = event as CustomEvent;
      const { fileName, onCancel, tabId } = customEvent.detail;
      setFileChangeDialog({
        open: true,
        fileName,
        onReload: async () => {
          try {
            const currentTabs = tabs;
            const tab = currentTabs.find(t => t.id === tabId);

            if (tab && tab.filePath && !tab.isNew) {
              // Use readFileByPath (custom Tauri command) instead of readFileFromPath
              // (FS plugin) to avoid scope/path issues on Windows.
              // reloadTabContent also silently syncs the Monaco model.
              const fileResult = await desktopApi.readFileByPath(tab.filePath);
              if (fileResult.error) {
                console.error('Failed to read file for reload:', fileResult.error);
              } else {
                reloadTabContent(tabId, fileResult.content);

                try {
                  const newHashInfo = await desktopApi.getFileHash(tab.filePath);
                  updateTabFileHash(tabId, newHashInfo);
                } catch (error) {
                  console.warn('Failed to update file hash after reload:', error);
                }
              }
            }
            setActiveTab(tabId);
          } catch (error) {
            console.error('Failed to reload file:', error);
          }
          setFileChangeDialog(prev => ({ ...prev, open: false }));
        },
        onCancel: async () => {
          try {
            await onCancel();
          } catch (error) {
            console.error('Failed to execute cancel handler:', error);
          }
          setFileChangeDialog(prev => ({ ...prev, open: false }));
        },
      });
    };

    window.addEventListener('fileChangeDetected', handleFileChangeDetected);
    return () => {
      window.removeEventListener('fileChangeDetected', handleFileChangeDetected);
    };
  }, [tabs, reloadTabContent, updateTabFileHash, setActiveTab, isInitialized]);

  const latest = useRef(activeTab);
  useEffect(() => {
    latest.current = activeTab;
    if (activeTab) knowBotFile(activeTab);
  }, [activeTab]);

  // Common file change detection handler
  const checkFileChange = useCallback(async (tab: Tab) => {
    if (!tab || tab.isNew || !tab.filePath) return;

    try {
      const hasChanged = await detectFileChange(tab);
      // A bot writes while its files are open. Asking each time would be in the way
      const after = hasChanged ? await contentAfterBot(tab) : undefined;
      if (after) {
        // What was typed while the file was read counts, and is looked at the next time
        if (latest.current?.id !== tab.id || latest.current.content !== tab.content) return;
        after.take();
        reloadTabContent(tab.id, after.content);
        updateTabFileHash(tab.id, after.hash);
        if (tab.isModified) setTabModified(tab.id, true);
        return;
      }
      if (hasChanged) {
        const event = new CustomEvent('fileChangeDetected', {
          detail: {
            fileName: tab.title,
            tabId: tab.id,
            onReload: async () => {
              try {
                const fileResult = await desktopApi.readFileByPath(tab.filePath!);
                if (!fileResult.error) {
                  reloadTabContent(tab.id, fileResult.content);
                  const newHashInfo = await desktopApi.getFileHash(tab.filePath!);
                  updateTabFileHash(tab.id, newHashInfo);
                }
                setActiveTab(tab.id);
              } catch (error) {
                console.error('Failed to reload file:', error);
              }
            },
            onCancel: async () => {
              setTabModified(tab.id, true);
              try {
                const newHashInfo = await desktopApi.getFileHash(tab.filePath!);
                updateTabFileHash(tab.id, newHashInfo);
              } catch (error) {
                console.warn('Failed to update file hash after cancel:', error);
              }
              setActiveTab(tab.id);
            },
          },
        });
        window.dispatchEvent(event);
      }
    } catch (error) {
      console.warn('Failed to check file change:', error);
    }
  }, [reloadTabContent, updateTabFileHash, setTabModified, setActiveTab]);

  const [revision, setRevision] = useState(0);
  // The user asks for what is on the disk now. What was edited here is only given
  // up after the same question as always. Fails when the file cannot be read.
  const refreshFile = useCallback(async () => {
    const tab = latest.current;
    if (!tab || tab.isNew || !tab.filePath) return;
    if (tab.isModified) {
      await checkFileChange(tab);
    } else {
      const file = await desktopApi.readFileByPath(tab.filePath);
      if (file.error) throw new Error(file.error);
      const hash = await desktopApi.getFileHash(tab.filePath);
      // Typed into or left meanwhile
      const now = latest.current;
      if (now?.id !== tab.id || now.content !== tab.content) return;
      if (file.content !== tab.content) reloadTabContent(tab.id, file.content);
      updateTabFileHash(tab.id, hash);
    }
    // Pictures and styles in it may be others, too
    setRevision((count) => count + 1);
  }, [checkFileChange, reloadTabContent, updateTabFileHash]);

  // Periodic file change check (every 5 seconds).
  // Stop polling while the file change dialog is open to prevent re-triggering.
  useEffect(() => {
    if (!isInitialized || fileChangeDialog.open) return;

    const interval = setInterval(() => {
      if (activeTab && !activeTab.isNew && activeTab.filePath) {
        checkFileChange(activeTab);
      }
    }, 5000);

    return () => clearInterval(interval);
  }, [isInitialized, activeTab, checkFileChange, fileChangeDialog.open]);

  return {
    fileChangeDialog,
    setFileChangeDialog,
    refreshFile,
    revision,
  };
};
